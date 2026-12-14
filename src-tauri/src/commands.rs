use serde::Serialize;
use std::collections::{HashMap, VecDeque};
#[cfg(not(target_os = "windows"))]
use std::path::Path;
#[cfg(not(target_os = "windows"))]
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::State;

use crate::config::{self, SourceConfig};
use crate::connections::{self, ConnectionsConfig};
use crate::display::{self, DisplayOverrides, HdrOverride, ResolutionOverride};
use crate::playback;
use crate::plex_library::{PlexLibrary, PlexServer};
use crate::source::jellyfin::{self, Flavor, JellyfinClient};
use crate::source::{
    plex, BackingRef, DetailDto, EpisodeContext, HubDto, ItemDto, MediaSource, PlaybackVersion,
    SectionDto,
};
use crate::AppState;

const PRODUCT: &str = "Vela";
/// Derived from Cargo.toml's `version` so it can't drift from package metadata.
/// Bumped on EVERY build (see scripts/bump.sh) so each build is uniquely
/// identifiable — in the window footer and in the bundle filename.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// UTC date the build was cut; updated alongside the version by scripts/bump.sh.
const BUILD_DATE: &str = "2026-11-16";

/// Project home, shown (and opened) from the build-info footer.
const REPO_URL: &str = "https://github.com/roethlar/vela";
const MAX_PAGE_SIZE: usize = 100;
const MAX_SEARCH_LEN: usize = 200;
const ALLOWED_SORTS: &[&str] = config::ALLOWED_SECTION_SORTS;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    authenticated: bool,
    server: Option<String>,
}

/// Version / build identity for the UI footer.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfoDto {
    version: String,
    /// UTC date the build was cut (YYYY-MM-DD), from the BUILD_DATE constant.
    build_date: String,
    repo_url: String,
}

/// A configured source, for the UI's source switcher / per-source filtering.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDto {
    id: String,
    name: String,
    kind: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinDto {
    id: String,
    code: String,
    client_identifier: String,
    /// plex.tv link URL for the 4-character PIN; opening it pre-fills the code.
    auth_url: String,
    /// Inline SVG QR encoding `auth_url`, for scanning from a phone.
    qr_svg: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlexServerChoiceDto {
    machine_identifier: String,
    name: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum LinkPollDto {
    Pending,
    ChooseServer { servers: Vec<PlexServerChoiceDto> },
    Connected { source: SourceDto },
}

pub(crate) enum PlexLinkSession {
    ChooseServer {
        created_at: Instant,
        client_identifier: String,
        token: String,
        servers: Vec<PlexServer>,
    },
    Connected {
        created_at: Instant,
        client_identifier: String,
        source: SourceDto,
    },
}

impl PlexLinkSession {
    fn created_at(&self) -> Instant {
        match self {
            Self::ChooseServer { created_at, .. } | Self::Connected { created_at, .. } => {
                *created_at
            }
        }
    }

    fn client_identifier(&self) -> &str {
        match self {
            Self::ChooseServer {
                client_identifier, ..
            }
            | Self::Connected {
                client_identifier, ..
            } => client_identifier,
        }
    }

    fn response(&self) -> LinkPollDto {
        match self {
            Self::ChooseServer { servers, .. } => LinkPollDto::ChooseServer {
                servers: server_choices(servers),
            },
            Self::Connected { source, .. } => LinkPollDto::Connected {
                source: source.clone(),
            },
        }
    }
}

pub(crate) type PlexLinkSessions = HashMap<String, PlexLinkSession>;

const PLEX_LINK_SESSION_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_PLEX_LINK_SESSIONS: usize = 8;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpvInfo {
    available: bool,
    /// The resolved mpv command/path Vela will actually launch (bare `mpv` if
    /// found on PATH, otherwise an absolute path), or null if none was found.
    path: Option<String>,
    /// The user's explicit override from config, if any (echoed back so the
    /// settings UI can show/edit it).
    configured_path: Option<String>,
    /// Whether an automated installer is available to install mpv from inside
    /// the app on this machine.
    can_auto_install: bool,
    /// Detected/manual install command the user can copy (e.g. `brew install mpv`),
    /// when the install method has a useful shell equivalent.
    install_command: Option<String>,
    /// What the automatic installer will do on this machine, or a manual hint if
    /// no supported automatic installer was found.
    install_description: String,
    /// Where to get mpv if the command doesn't apply.
    install_url: String,
}

#[tauri::command]
pub async fn get_durable_state_status(
    state: State<'_, AppState>,
) -> Result<crate::durable::DurableStateStatus, String> {
    Ok(state.durable_gate.lock().await.status.clone())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DurableRecoveryResult {
    status: crate::durable::DurableStateStatus,
    recovered: bool,
    backup_file_name: Option<String>,
    reconnect_required: bool,
    restored_version: Option<crate::durable::DurableRollbackVersion>,
    error: Option<String>,
}

#[tauri::command]
pub async fn retry_durable_state(
    state: State<'_, AppState>,
) -> Result<crate::durable::DurableStateStatus, String> {
    let incomplete_gate = {
        let gate = state.durable_gate.lock().await;
        if gate.recovery_incomplete() {
            Some(gate.clone())
        } else {
            None
        }
    };
    if let Some(gate) = incomplete_gate {
        let transaction = tauri::async_runtime::spawn_blocking(move || {
            crate::durable::resume_incomplete_recovery(gate)
        })
        .await
        .map_err(|_| "could not retry Vela's recorded recovery".to_string())?;
        if let crate::durable::RecoveryTransaction::Failed { gate, .. } = transaction {
            let status = gate.status.clone();
            *state.registry.lock().await = crate::source::SourceRegistry::default();
            *state.durable_gate.lock().await = gate;
            crate::durable::set_commands_ready(false);
            return Ok(status);
        }
    }
    let loaded = tauri::async_runtime::spawn_blocking(crate::durable::load)
        .await
        .map_err(|_| "could not retry Vela's durable state".to_string())?;
    match loaded {
        Ok(ready) => {
            let gate = crate::durable::DurableGate::ready();
            let status = gate.status.clone();
            *state.registry.lock().await = ready.registry;
            *state.durable_gate.lock().await = gate;
            crate::durable::set_commands_ready(true);
            Ok(status)
        }
        Err(failure) => {
            *state.registry.lock().await = crate::source::SourceRegistry::default();
            let status = failure.gate.status.clone();
            *state.durable_gate.lock().await = failure.gate;
            crate::durable::set_commands_ready(false);
            Ok(status)
        }
    }
}

#[tauri::command]
pub async fn recover_invalid_file(
    file: crate::durable::DurableFile,
    state: State<'_, AppState>,
) -> Result<DurableRecoveryResult, String> {
    run_file_recovery(file, None, state).await
}

#[tauri::command]
pub async fn rollback_invalid_file(
    file: crate::durable::DurableFile,
    version_id: String,
    state: State<'_, AppState>,
) -> Result<DurableRecoveryResult, String> {
    run_file_recovery(file, Some(version_id), state).await
}

async fn run_file_recovery(
    file: crate::durable::DurableFile,
    version_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<DurableRecoveryResult, String> {
    let expected_gate = state.durable_gate.lock().await.clone();
    let eligible = match version_id.as_deref() {
        Some(version_id) => expected_gate.can_rollback(file, version_id),
        None => expected_gate.can_recover(file),
    };
    if !eligible {
        return Ok(DurableRecoveryResult {
            status: expected_gate.status.clone(),
            recovered: false,
            backup_file_name: None,
            reconnect_required: false,
            restored_version: None,
            error: Some("Recovery is not available for the file's current status.".to_string()),
        });
    }
    let transaction = tauri::async_runtime::spawn_blocking(move || match version_id {
        Some(version_id) => {
            crate::durable::rollback_invalid_file(file, &version_id, expected_gate)
        }
        None => crate::durable::recover_invalid_file(file, expected_gate),
    })
    .await
    .map_err(|_| "Vela could not safely run file recovery.".to_string())?;

    match transaction {
        crate::durable::RecoveryTransaction::Changed {
            backup_file_name,
            reconnect_required,
            restored_version,
        } => {
            let loaded = tauri::async_runtime::spawn_blocking(crate::durable::load)
                .await
                .map_err(|_| "Vela could not safely verify file recovery.".to_string())?;
            match loaded {
                Ok(ready) => {
                    let gate = crate::durable::DurableGate::ready();
                    let status = gate.status.clone();
                    *state.registry.lock().await = ready.registry;
                    *state.durable_gate.lock().await = gate;
                    crate::durable::set_commands_ready(true);
                    Ok(DurableRecoveryResult {
                        status,
                        recovered: true,
                        backup_file_name: Some(backup_file_name),
                        reconnect_required,
                        restored_version,
                        error: None,
                    })
                }
                Err(failure) => {
                    let status = failure.gate.status.clone();
                    *state.registry.lock().await = crate::source::SourceRegistry::default();
                    *state.durable_gate.lock().await = failure.gate;
                    crate::durable::set_commands_ready(false);
                    Ok(DurableRecoveryResult {
                        status,
                        recovered: true,
                        backup_file_name: Some(backup_file_name),
                        reconnect_required,
                        restored_version,
                        error: Some(
                            "The damaged file was preserved, but another file still requires attention."
                                .to_string(),
                        ),
                    })
                }
            }
        }
        crate::durable::RecoveryTransaction::Stale => {
            let loaded = tauri::async_runtime::spawn_blocking(crate::durable::load)
                .await
                .map_err(|_| "Vela could not safely recheck the changed file.".to_string())?;
            let status = match loaded {
                Ok(ready) => {
                    let gate = crate::durable::DurableGate::ready();
                    let status = gate.status.clone();
                    *state.registry.lock().await = ready.registry;
                    *state.durable_gate.lock().await = gate;
                    crate::durable::set_commands_ready(true);
                    status
                }
                Err(failure) => {
                    let status = failure.gate.status.clone();
                    *state.registry.lock().await = crate::source::SourceRegistry::default();
                    *state.durable_gate.lock().await = failure.gate;
                    crate::durable::set_commands_ready(false);
                    status
                }
            };
            Ok(DurableRecoveryResult {
                status,
                recovered: false,
                backup_file_name: None,
                reconnect_required: false,
                restored_version: None,
                error: Some(
                    "The file changed after Vela detected the problem. Review the new status and try again."
                        .to_string(),
                ),
            })
        }
        crate::durable::RecoveryTransaction::Failed {
            gate,
            backup_file_name,
            message,
        } => {
            let status = gate.status.clone();
            *state.registry.lock().await = crate::source::SourceRegistry::default();
            *state.durable_gate.lock().await = gate;
            crate::durable::set_commands_ready(false);
            Ok(DurableRecoveryResult {
                status,
                recovered: false,
                backup_file_name,
                reconnect_required: false,
                restored_version: None,
                error: Some(message.to_string()),
            })
        }
    }
}

#[tauri::command]
pub fn exit_vela(app: tauri::AppHandle) {
    app.exit(0);
}

// ---- status & auth -------------------------------------------------------

#[tauri::command]
pub async fn get_status(state: State<'_, AppState>) -> Result<StatusDto, String> {
    crate::durable::ensure_commands_ready()?;
    let reg = state.registry.lock().await;
    let first = reg.all().first();
    Ok(StatusDto {
        authenticated: !reg.is_empty(),
        server: first.map(|s| s.name()),
    })
}

/// Version / build identity for the UI footer (synchronous — all constants).
#[tauri::command]
pub fn get_app_info() -> AppInfoDto {
    AppInfoDto {
        version: VERSION.to_string(),
        build_date: BUILD_DATE.to_string(),
        repo_url: REPO_URL.to_string(),
    }
}

/// List configured sources, for the UI's switcher and per-source filtering.
#[tauri::command]
pub async fn get_sources(state: State<'_, AppState>) -> Result<Vec<SourceDto>, String> {
    crate::durable::ensure_commands_ready()?;
    let reg = state.registry.lock().await;
    Ok(reg
        .all()
        .iter()
        .map(|s| SourceDto {
            id: s.id(),
            name: s.name(),
            kind: s.kind().to_string(),
        })
        .collect())
}

// ---- adding sources (Jellyfin/Emby) -------------------------------------
//
// These connect to the user's *server* (to obtain an access token) — they do
// not gate Vela itself. Username/password is the normal path; a pre-issued API
// key is the headless fallback.

/// Connect a Jellyfin/Emby server with username + password (password may be
/// empty for open accounts). Persists the issued token and registers the source.
#[tauri::command]
pub async fn connect_jellyfin(
    kind: String,
    base_url: String,
    username: String,
    password: String,
    state: State<'_, AppState>,
) -> Result<SourceDto, String> {
    crate::durable::ensure_commands_ready()?;
    let flavor = Flavor::from_kind(&kind).ok_or("unknown server kind")?;
    let base = normalize_base_url(&base_url)?;
    let authed = JellyfinClient::authenticate(flavor, &base, &username, &password).await?;
    let cfg = SourceConfig {
        id: format!("{}-{}", kind, uuid::Uuid::new_v4()),
        kind,
        name: authed.server_name,
        base_url: base,
        access_token: Some(authed.token),
        api_key: None,
        user_id: Some(authed.user_id),
        device_id: Some(authed.device_id),
        machine_identifier: None,
    };
    register_source(&state, cfg).await
}

/// Connect with a pre-issued API key / access token (headless/preconfigured
/// servers). `user_id` is optional — the server's first user is used if omitted.
#[tauri::command]
pub async fn connect_jellyfin_token(
    kind: String,
    base_url: String,
    api_key: String,
    user_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<SourceDto, String> {
    crate::durable::ensure_commands_ready()?;
    let flavor = Flavor::from_kind(&kind).ok_or("unknown server kind")?;
    let base = normalize_base_url(&base_url)?;
    let authed = JellyfinClient::from_api_key(flavor, &base, &api_key, user_id.as_deref()).await?;
    let cfg = SourceConfig {
        id: format!("{}-{}", kind, uuid::Uuid::new_v4()),
        kind,
        name: authed.server_name,
        base_url: base,
        access_token: None,
        api_key: Some(api_key),
        user_id: Some(authed.user_id),
        device_id: Some(authed.device_id),
        machine_identifier: None,
    };
    register_source(&state, cfg).await
}

/// Remove one configured source by id, regardless of provider. Credentials are
/// stored per row, so removing one Plex server cannot affect another server or
/// account.
#[tauri::command]
pub async fn remove_source(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let _source_guard = state.source_lock.lock().await;
    let id2 = id.clone();
    config_store(move || connections::update(move |cfg| remove_source_config(cfg, &id2))).await?;
    state.registry.lock().await.remove(&id);
    Ok(())
}

fn remove_source_config(cfg: &mut ConnectionsConfig, source_id: &str) -> Result<(), String> {
    if !cfg.sources.iter().any(|source| source.id == source_id) {
        return Err("no such source".to_string());
    }
    cfg.sources.retain(|source| source.id != source_id);
    Ok(())
}

/// Persist a source config and add it to the live registry.
async fn register_source(
    state: &State<'_, AppState>,
    cfg: SourceConfig,
) -> Result<SourceDto, String> {
    let _source_guard = state.source_lock.lock().await;
    let source = jellyfin::build_source(&cfg)?;
    let dto = SourceDto {
        id: source.id(),
        name: source.name(),
        kind: source.kind().to_string(),
    };
    config_store(move || {
        connections::update(move |stored| stored.upsert(cfg))
    })
    .await
    .map_err(|e| format!("connected but failed to save the connection: {e}"))?;
    state.registry.lock().await.upsert(source);
    Ok(dto)
}

async fn config_store<T, F>(operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|error| format!("config task failed: {error}"))?
}

/// Normalize a user-entered server URL: default to http:// if no scheme, trim `/`.
fn normalize_base_url(input: &str) -> Result<String, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("server URL is required".into());
    }
    let s = if s.starts_with("http://") || s.starts_with("https://") {
        s.to_string()
    } else {
        format!("http://{s}")
    };
    Ok(s.trim_end_matches('/').to_string())
}

/// Request a plex.tv device PIN; the user enters the code at plex.tv/link.
#[tauri::command]
pub async fn link_begin() -> Result<PinDto, String> {
    crate::durable::ensure_commands_ready()?;
    let client_identifier = uuid::Uuid::new_v4().to_string();
    let client = plextv_client()?;
    let resp = client
        .post("https://plex.tv/api/v2/pins")
        .query(&[("strong", "false")])
        .header("X-Plex-Product", PRODUCT)
        .header("X-Plex-Version", VERSION)
        .header("X-Plex-Client-Identifier", &client_identifier)
        .header("Accept", "application/xml")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("plex.tv error while starting link: {}", status));
    }
    let id = attr(&body, "id").ok_or("no pin id in response")?;
    let code = attr(&body, "code").ok_or("no pin code in response")?;

    // `strong=false` yields the short code intended for the Plex link page.
    // The hosted Auth App URL is a different flow and rejects these weak PINs.
    let auth_url = plex_link_url(&code);
    // Render the QR as an <img>-able data URI rather than raw SVG injected with
    // {@html}, so the frontend never inline-injects backend markup.
    let qr_svg = qrcode::QrCode::new(auth_url.as_bytes())
        .ok()
        .map(|c| {
            use qrcode::render::svg;
            let svg = c
                .render()
                .min_dimensions(220, 220)
                .quiet_zone(true)
                .dark_color(svg::Color("#101014"))
                .light_color(svg::Color("#ffffff"))
                .build();
            use base64::Engine;
            format!(
                "data:image/svg+xml;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(svg)
            )
        })
        .unwrap_or_default();

    Ok(PinDto {
        id,
        code,
        client_identifier,
        auth_url,
        qr_svg,
    })
}

const MPV_INSTALL_URL: &str = "https://mpv.io/installation/";

#[derive(Clone)]
struct MpvInstallInfo {
    can_auto_install: bool,
    install_command: Option<String>,
    install_description: String,
    install_url: String,
}

#[cfg(not(target_os = "windows"))]
#[derive(Clone)]
struct CommandInstaller {
    program: String,
    args: Vec<String>,
    display_command: String,
    description: String,
}

#[cfg(not(target_os = "windows"))]
impl CommandInstaller {
    fn info(self) -> MpvInstallInfo {
        MpvInstallInfo {
            can_auto_install: true,
            install_command: Some(self.display_command),
            install_description: self.description,
            install_url: MPV_INSTALL_URL.to_string(),
        }
    }
}

/// Whether mpv is available, where it resolved, the user's override (if any),
/// plus the install method/hint for this machine.
#[tauri::command]
pub fn check_mpv() -> Result<MpvInfo, String> {
    let install = mpv_install_info();
    let resolved = crate::player::external::resolve_mpv()?;
    let configured_path = config::load_config()
        .map_err(|_| "could not read Vela settings".to_string())?
        .mpv_path
        .filter(|s| !s.trim().is_empty());
    Ok(MpvInfo {
        available: resolved.is_some(),
        path: resolved,
        configured_path,
        can_auto_install: install.can_auto_install,
        install_command: install.install_command,
        install_description: install.install_description,
        install_url: install.install_url,
    })
}

#[cfg(target_os = "windows")]
fn mpv_install_info() -> MpvInstallInfo {
    MpvInstallInfo {
        can_auto_install: true,
        install_command: None,
        install_description: "Downloads a CPU-compatible mpv build into your user profile"
            .to_string(),
        install_url: MPV_INSTALL_URL.to_string(),
    }
}

#[cfg(target_os = "macos")]
fn mpv_install_info() -> MpvInstallInfo {
    if let Some(installer) = mpv_command_installer() {
        return installer.info();
    }

    MpvInstallInfo {
        can_auto_install: false,
        install_command: Some(macos_manual_install_command()),
        install_description: "Install mpv with Homebrew or MacPorts, then restart Vela".to_string(),
        install_url: MPV_INSTALL_URL.to_string(),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn mpv_install_info() -> MpvInstallInfo {
    if let Some(installer) = mpv_command_installer() {
        return installer.info();
    }

    MpvInstallInfo {
        can_auto_install: false,
        install_command: Some(linux_manual_install_command()),
        install_description: "Install mpv with your distro's package manager, then restart Vela"
            .to_string(),
        install_url: MPV_INSTALL_URL.to_string(),
    }
}

#[cfg(target_os = "macos")]
fn mpv_command_installer() -> Option<CommandInstaller> {
    let brew = find_executable(&["/opt/homebrew/bin/brew", "/usr/local/bin/brew", "brew"])?;
    Some(CommandInstaller {
        program: brew,
        args: strings(&["install", "mpv"]),
        display_command: "brew install mpv".to_string(),
        description: "Uses Homebrew to install mpv".to_string(),
    })
}

#[cfg(target_os = "macos")]
fn macos_manual_install_command() -> String {
    if find_executable(&["/opt/local/bin/port", "port"]).is_some() {
        "sudo port install mpv".to_string()
    } else {
        "brew install mpv".to_string()
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Clone, Copy)]
struct LinuxPackageManager {
    candidates: &'static [&'static str],
    args: &'static [&'static str],
    display_command: &'static str,
    description: &'static str,
}

#[cfg(all(unix, not(target_os = "macos")))]
const LINUX_PACKAGE_MANAGERS: &[LinuxPackageManager] = &[
    LinuxPackageManager {
        candidates: &["/usr/bin/apt-get", "apt-get"],
        args: &["install", "-y", "mpv"],
        display_command: "pkexec apt-get install -y mpv",
        description: "Uses apt through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/usr/bin/dnf", "dnf"],
        args: &["install", "-y", "mpv"],
        display_command: "pkexec dnf install -y mpv",
        description: "Uses dnf through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/usr/bin/yum", "yum"],
        args: &["install", "-y", "mpv"],
        display_command: "pkexec yum install -y mpv",
        description: "Uses yum through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/usr/bin/pacman", "pacman"],
        args: &["-S", "--noconfirm", "mpv"],
        display_command: "pkexec pacman -S --noconfirm mpv",
        description: "Uses pacman through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/usr/bin/zypper", "zypper"],
        args: &["--non-interactive", "install", "mpv"],
        display_command: "pkexec zypper --non-interactive install mpv",
        description: "Uses zypper through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/sbin/apk", "/usr/sbin/apk", "apk"],
        args: &["add", "mpv"],
        display_command: "pkexec apk add mpv",
        description: "Uses apk through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/usr/bin/xbps-install", "xbps-install"],
        args: &["-Sy", "mpv"],
        display_command: "pkexec xbps-install -Sy mpv",
        description: "Uses xbps through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/usr/bin/eopkg", "eopkg"],
        args: &["install", "-y", "mpv"],
        display_command: "pkexec eopkg install -y mpv",
        description: "Uses eopkg through PolicyKit to install mpv",
    },
    LinuxPackageManager {
        candidates: &["/usr/bin/snap", "snap"],
        args: &["install", "mpv"],
        display_command: "pkexec snap install mpv",
        description: "Uses snap through PolicyKit to install mpv",
    },
];

#[cfg(all(unix, not(target_os = "macos")))]
fn mpv_command_installer() -> Option<CommandInstaller> {
    if let Some(brew) = find_executable(&["/home/linuxbrew/.linuxbrew/bin/brew", "brew"]) {
        return Some(CommandInstaller {
            program: brew,
            args: strings(&["install", "mpv"]),
            display_command: "brew install mpv".to_string(),
            description: "Uses Homebrew on Linux to install mpv".to_string(),
        });
    }

    if let Some(nix) = find_executable(&["/usr/bin/nix", "nix"]) {
        return Some(CommandInstaller {
            program: nix,
            args: strings(&["profile", "install", "nixpkgs#mpv"]),
            display_command: "nix profile install nixpkgs#mpv".to_string(),
            description: "Uses a per-user Nix profile to install mpv".to_string(),
        });
    }

    let pkexec = find_executable(&["/usr/bin/pkexec", "pkexec"])?;
    for manager in LINUX_PACKAGE_MANAGERS {
        if let Some(program) = find_executable(manager.candidates) {
            let mut args = Vec::with_capacity(manager.args.len() + 1);
            args.push(program);
            args.extend(strings(manager.args));
            return Some(CommandInstaller {
                program: pkexec,
                args,
                display_command: manager.display_command.to_string(),
                description: manager.description.to_string(),
            });
        }
    }

    None
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_manual_install_command() -> String {
    if find_executable(&["/home/linuxbrew/.linuxbrew/bin/brew", "brew"]).is_some() {
        return "brew install mpv".to_string();
    }
    if find_executable(&["/usr/bin/nix", "nix"]).is_some() {
        return "nix profile install nixpkgs#mpv".to_string();
    }

    for manager in LINUX_PACKAGE_MANAGERS {
        if find_executable(manager.candidates).is_some() {
            return manager.display_command.replacen("pkexec", "sudo", 1);
        }
    }

    "Install mpv with your distro's package manager".to_string()
}

#[cfg(not(target_os = "windows"))]
fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[cfg(not(target_os = "windows"))]
fn find_executable(candidates: &[&str]) -> Option<String> {
    for candidate in candidates {
        if candidate.contains(std::path::MAIN_SEPARATOR) {
            if Path::new(candidate).is_file() {
                return Some((*candidate).to_string());
            }
        } else if Command::new(candidate)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
        {
            return Some((*candidate).to_string());
        }
    }
    None
}

/// Set (or clear) the explicit mpv path override. Passing an empty/None value
/// clears it and falls back to auto-discovery. A non-empty path is validated —
/// it must point at a real file that runs as mpv — so a typo can't silently
/// disable playback. Returns the refreshed mpv status.
#[tauri::command]
pub fn set_mpv_path(path: Option<String>) -> Result<MpvInfo, String> {
    let trimmed = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    if let Some(p) = &trimmed {
        if !std::path::Path::new(p).is_file() {
            return Err(format!(
                "No file exists at that path: {p}\nPick the mpv executable (mpv.exe on Windows)."
            ));
        }
        if !crate::player::external::mpv_usable(p) {
            // The Windows community builds ship as CPU-specific variants, so a
            // crash-on-launch there is usually a too-new build; elsewhere it's a
            // wrong file or a non-executable bit. Keep the hint platform-apt.
            let hint = if cfg!(target_os = "windows") {
                "\n\nThis often means it's a build for a newer CPU (an AVX2 / \"v3\" build) than this machine supports. Use Install mpv to fetch a matching build, or get the plain \"x86_64\" (not \"v3\") build from mpv.io."
            } else {
                "\n\nMake sure it's the mpv binary and that it's marked executable."
            };
            return Err(format!("That mpv exists but won't run: {p}{hint}"));
        }
    }
    let to_store = trimmed.clone();
    config::update(move |cfg| {
        cfg.mpv_path = to_store;
        Ok(())
    })?;
    check_mpv()
}

/// Advanced mpv configuration the user controls from Settings: free-form extra
/// options and whether to load their own `mpv.conf`. Echoed back so the UI can
/// populate the fields.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpvAdvanced {
    pub extra_args: String,
    pub use_own_config: bool,
    /// Black-bar cropping mode: `"off" | "manual" | "auto"` (see config
    /// `mpv_autocrop`). Always one of the three for the UI to bind to.
    pub autocrop: String,
    /// Marker skip policy per kind, already resolved through the documented
    /// missing-field default, so the UI always has a concrete value to bind.
    /// No Settings control reads these yet — the controls land in the same
    /// commit that makes them affect playback.
    pub skip_intros: config::SkipPolicy,
    pub skip_credits: config::SkipPolicy,
    pub skip_commercials: config::SkipPolicy,
    /// Current playback quality, already resolved through its default so the UI
    /// always has a concrete value to bind: `"original"`, `"automatic"`, or a
    /// tier id.
    pub playback_quality: String,
    /// The full ladder, so Settings can render labels and bitrates without
    /// duplicating the table in TypeScript. Per-file filtering happens at play
    /// time, not here — this is the global ceiling the user is choosing.
    pub quality_tiers: Vec<crate::source::QualityTier>,
}

#[tauri::command]
pub fn get_mpv_advanced() -> Result<MpvAdvanced, String> {
    let cfg =
        config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    Ok(MpvAdvanced {
        extra_args: cfg.mpv_extra_args.unwrap_or_default(),
        use_own_config: cfg.mpv_use_own_config.unwrap_or(false),
        autocrop: autocrop_from_config(cfg.mpv_autocrop.as_deref())?,
        skip_intros: config::SkipPolicy::resolve(cfg.skip_intros),
        skip_credits: config::SkipPolicy::resolve(cfg.skip_credits),
        skip_commercials: config::SkipPolicy::resolve(cfg.skip_commercials),
        playback_quality: config::playback_quality(cfg.playback_quality.as_deref()),
        quality_tiers: crate::source::QUALITY_TIERS.to_vec(),
    })
}

/// What a title's quality submenu may offer for one exact copy.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityOptionsDto {
    /// Whether an "Original" entry belongs in the menu at all.
    pub can_direct_play: bool,
    pub source_bitrate_kbps: u32,
    pub source_height: u32,
    /// Only the tiers this server will actually deliver for this copy. Empty
    /// when it will not convert, which the menu renders as no submenu.
    pub tiers: Vec<crate::source::QualityTier>,
}

/// Options for one copy, resolved on demand.
///
/// Deliberately NOT called when the context menu opens: for Plex this costs a
/// decision round trip per version, and paying that on every right-click would
/// make the menu feel slow for the many users who never transcode. The frontend
/// calls this when the quality submenu is opened.
/// `item`, when given, pins the answer to the version that will ACTUALLY play.
/// Without it the source falls back to its default media entry while the play
/// path uses the policy's choice, so a title with several versions could be
/// described by one and played as another — offering a tier that then degrades
/// to Original, or hiding one that was available (finding `or-6`, codex
/// openreview 2026-07-26). An explicit `version_id` still wins.
#[tauri::command]
pub async fn quality_options(
    state: tauri::State<'_, AppState>,
    item_key: String,
    item: Option<ItemDto>,
    version_id: Option<String>,
) -> Result<QualityOptionsDto, String> {
    let (source, raw) = {
        let registry = state.registry.lock().await;
        registry.route(&item_key)?
    };
    let pinned = match (version_id, item) {
        (Some(explicit), _) => Some(explicit),
        (None, Some(item)) => selected_version_for(&state, &item, &source.id(), &raw).await,
        (None, None) => None,
    };
    let options = source.playback_options(&raw, pinned.as_deref()).await?;
    Ok(QualityOptionsDto {
        can_direct_play: options.can_direct_play,
        source_bitrate_kbps: options.source_bitrate_kbps,
        source_height: options.source_height,
        tiers: options.tiers,
    })
}

/// The version the play path would choose for `item`, when that choice lands on
/// the copy this menu row is about.
///
/// Read-only: `select_playback_version` probes and ranks but writes nothing, and
/// its Ask-mode `Choice` is a returned value rather than an enqueued prompt — so
/// asking it here cannot pop a dialog. Every uncertainty answers `None`, which
/// is the previous behaviour: the source's own default version.
async fn selected_version_for(
    state: &AppState,
    item: &ItemDto,
    source_id: &str,
    raw_item_key: &str,
) -> Option<String> {
    match select_playback_version(state, item, None, None, None, false, None).await {
        Ok(PlaybackSelectionOutcome::Ready { selection, .. }) => {
            // Only when the policy picked the very copy being described. For a
            // multi-copy title the menu asks per copy, and the policy's winner
            // may be a different one — whose version id means nothing here.
            (selection.source_id == source_id && selection.raw_item_key == raw_item_key)
                .then_some(selection.version_id)
                .flatten()
        }
        // Ambiguous under Ask, or nothing playable: describe the default.
        Ok(PlaybackSelectionOutcome::Choice(_)) | Err(_) => None,
    }
}

/// The three resolved marker policies for one play. Resolved once, before
/// stream resolution, so `playback::play` never reads config to decide what
/// skipping should do.
#[derive(Debug, Clone, Copy)]
pub struct SkipPolicies {
    pub intro: config::SkipPolicy,
    pub credits: config::SkipPolicy,
    pub commercial: config::SkipPolicy,
}

impl SkipPolicies {
    fn load() -> Result<Self, PlayFailure> {
        let cfg = config::load_config()
            .map_err(|_| PlayFailure::unavailable("could not read Vela settings".to_string()))?;
        Ok(Self {
            intro: config::SkipPolicy::resolve(cfg.skip_intros),
            credits: config::SkipPolicy::resolve(cfg.skip_credits),
            commercial: config::SkipPolicy::resolve(cfg.skip_commercials),
        })
    }

    fn any_enabled(&self) -> bool {
        !(self.intro.is_off() && self.credits.is_off() && self.commercial.is_off())
    }
}

fn skip_policy_for(
    kind: crate::source::MarkerKind,
    policies: &SkipPolicies,
) -> config::SkipPolicy {
    match kind {
        crate::source::MarkerKind::Intro => policies.intro,
        crate::source::MarkerKind::Credits => policies.credits,
        crate::source::MarkerKind::Commercial => policies.commercial,
    }
}

/// Decode the persisted autocrop value. A missing value means `"off"`;
/// an unrecognised stored value is invalid instead of being normalised.
fn autocrop_from_config(value: Option<&str>) -> Result<String, String> {
    match value {
        None | Some("off") => Ok("off".to_string()),
        Some("manual") => Ok("manual".to_string()),
        Some("auto") => Ok("auto".to_string()),
        Some(_) => Err("invalid saved autocrop mode".to_string()),
    }
}

/// Persist the advanced mpv settings. No validation of `extra_args` — these are the
/// user's own machine and their own call; a bad option just makes mpv refuse to
/// launch, which surfaces as a normal playback error. An empty `extra_args` clears
/// the override. `autocrop` is optional so older frontends that don't send it leave
/// the mode unchanged; when present it must be one of the known three states.
///
/// The three marker policies are optional for the same reason. Each is stored
/// explicitly rather than collapsed to `None` for the default value: an
/// explicit choice stays explicit, so changing the product default later cannot
/// silently move a user who deliberately picked today's default.
#[tauri::command]
pub fn set_mpv_advanced(
    extra_args: String,
    use_own_config: bool,
    autocrop: Option<String>,
    skip_intros: Option<config::SkipPolicy>,
    skip_credits: Option<config::SkipPolicy>,
    skip_commercials: Option<config::SkipPolicy>,
    playback_quality: Option<String>,
) -> Result<(), String> {
    let trimmed = extra_args.trim().to_string();
    config::update(move |cfg| {
        cfg.mpv_extra_args = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        cfg.mpv_use_own_config = Some(use_own_config);
        if let Some(mode) = autocrop.as_deref() {
            // Store `None` for "off" so the config stays sparse; missing = off.
            cfg.mpv_autocrop = match mode {
                "off" => None,
                "manual" | "auto" => Some(mode.to_string()),
                _ => return Err("unknown autocrop mode".to_string()),
            };
        }
        if let Some(policy) = skip_intros {
            cfg.skip_intros = Some(policy);
        }
        if let Some(policy) = skip_credits {
            cfg.skip_credits = Some(policy);
        }
        if let Some(policy) = skip_commercials {
            cfg.skip_commercials = Some(policy);
        }
        if let Some(quality) = &playback_quality {
            // Reject here rather than writing a value the loader would later
            // refuse: an invalid setting must never reach the file.
            let known = quality == config::PLAYBACK_QUALITY_ORIGINAL
                || quality == config::PLAYBACK_QUALITY_AUTOMATIC
                || crate::source::QUALITY_TIERS
                    .iter()
                    .any(|tier| tier.id == quality);
            if !known {
                return Err("unknown playback quality".to_string());
            }
            cfg.playback_quality = Some(quality.clone());
        }
        Ok(())
    })
}

/// Decode the persisted Continue Playing mode. A missing value keeps the
/// documented `"only-tv"` default; any other unknown stored value is invalid.
fn continue_playing_from_config(value: Option<&str>) -> Result<String, String> {
    match value {
        Some("off") => Ok("off".to_string()),
        Some("on") => Ok("on".to_string()),
        None | Some("only-tv") => Ok("only-tv".to_string()),
        Some(_) => Err("invalid saved Continue Playing mode".to_string()),
    }
}

#[tauri::command]
pub fn get_continue_playing() -> Result<String, String> {
    let cfg =
        config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    continue_playing_from_config(cfg.continue_playing.as_deref())
}

#[tauri::command]
pub fn set_continue_playing(mode: String) -> Result<String, String> {
    if !matches!(mode.as_str(), "off" | "on" | "only-tv") {
        return Err("unknown Continue Playing mode".to_string());
    }
    let stored = (mode != "only-tv").then(|| mode.clone());
    config::update(move |cfg| {
        cfg.continue_playing = stored;
        Ok(())
    })?;
    Ok(mode)
}

#[tauri::command]
pub fn get_mpv_window_mode() -> Result<String, String> {
    let cfg = config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    config::MpvWindowMode::from_config(cfg.mpv_window_mode.as_deref())
        .map(|mode| mode.as_str().to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerDto {
    player: &'static str,
    offered: bool,
    note: Option<&'static str>,
}

/// Keep the choice visible on supported hosts even when this installation
/// lacks the library; `note` explains availability and restart requirements.
fn player_offered(platform: &str) -> bool {
    matches!(platform, "linux" | "windows" | "macos")
}

#[tauri::command]
pub async fn get_player(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<PlayerDto, String> {
    use crate::player::PlayerKind;
    let saved = tauri::async_runtime::spawn_blocking(|| {
        let cfg = config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
        Ok::<_, String>(PlayerKind::from_setting(cfg.player.as_deref()))
    })
    .await
    .map_err(|_| "could not read Vela settings".to_string())??;
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    let note = {
        let probe_app = app.clone();
        let known = tauri::async_runtime::spawn_blocking(move || {
            crate::player::EmbeddedHost::known_availability(&probe_app)
        })
        .await
        .map_err(|_| "could not check the video player".to_string())?;
        // An external choice only checks what is known without loading the
        // library. The real availability check may ask the window and load it.
        let available = if saved == PlayerKind::Embedded {
            crate::player::embedded_availability(&state.embedded, Some(&app)).await
        } else {
            Ok(())
        };
        crate::player::settings_note(
            saved,
            &crate::player::embedded::startup::decision(),
            available,
            known,
        )
    };
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    let note = {
        let _ = (app, state);
        (saved == PlayerKind::Embedded)
            .then(|| crate::player::EmbeddedUnavailable::NotOnThisSystem.settings_note())
    };
    Ok(PlayerDto {
        player: saved.as_str(),
        offered: player_offered(std::env::consts::OS),
        note,
    })
}

#[tauri::command]
pub async fn set_player(
    player: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<PlayerDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        config::update(move |cfg| apply_player(cfg, &player))
    })
    .await
    .map_err(|_| "could not save the video player".to_string())??;
    get_player(app, state).await
}

fn apply_player(cfg: &mut config::AppConfig, player: &str) -> Result<(), String> {
    cfg.player = match player {
        "external" => None,
        "embedded" => Some(player.to_string()),
        _ => return Err("unknown video player".to_string()),
    };
    Ok(())
}

#[tauri::command]
pub fn get_mpv_tls_verify() -> Result<bool, String> {
    let cfg = config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    Ok(cfg.mpv_tls_verify != Some(false))
}

#[tauri::command]
pub fn set_mpv_tls_verify(verify: bool) -> Result<bool, String> {
    config::update(move |cfg| {
        cfg.mpv_tls_verify = Some(verify);
        Ok(())
    })?;
    Ok(verify)
}

/// Set how the first player window of a run opens. Remember is the default
/// and is stored as no value. Leaving remember removes the stored window in
/// the same write, so nothing of it is kept or read again.
#[tauri::command]
pub fn set_mpv_window_mode(mode: String) -> Result<String, String> {
    let resolved = match mode.as_str() {
        "remember" | "fullscreen" | "default" => config::MpvWindowMode::from_config(Some(&mode))?,
        _ => return Err("unknown player window setting".to_string()),
    };
    config::update(move |cfg| {
        apply_mpv_window_mode(cfg, resolved);
        Ok(())
    })?;
    Ok(resolved.as_str().to_string())
}

fn apply_mpv_window_mode(cfg: &mut config::AppConfig, mode: config::MpvWindowMode) {
    if mode == config::MpvWindowMode::Remember {
        cfg.mpv_window_mode = None;
    } else {
        cfg.mpv_window_mode = Some(mode.as_str().to_string());
        cfg.mpv_window = None;
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackPreferencesDto {
    policy: crate::selection::PlaybackSourcePolicy,
    resolution_override: Option<String>,
    hdr_override: Option<String>,
    detected_display: display::DisplayProfile,
    effective_display: display::DisplayProfile,
}

fn playback_display_overrides(cfg: &config::AppConfig) -> Result<DisplayOverrides, String> {
    Ok(DisplayOverrides {
        resolution: ResolutionOverride::from_config(
            cfg.playback_display_resolution.as_deref(),
        )?,
        hdr: HdrOverride::from_config(cfg.playback_display_hdr.as_deref())?,
    })
}

#[tauri::command]
pub async fn get_playback_preferences(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<PlaybackPreferencesDto, String> {
    let cfg =
        config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    // The display the latest play, of either player, observed.
    let observed = state
        .playback_window_session
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .latest()
        .map(|session| session.observation.display_snapshot());
    let detected_display = display::detect_profile(&app, observed).await;
    let overrides = playback_display_overrides(&cfg)?;
    Ok(PlaybackPreferencesDto {
        policy: crate::selection::PlaybackSourcePolicy::from_config(
            cfg.playback_source_policy.as_deref(),
        )?,
        resolution_override: overrides
            .resolution
            .map(|value| value.as_str().to_string()),
        hdr_override: overrides.hdr.map(|value| value.as_str().to_string()),
        effective_display: display::apply_overrides(&detected_display, overrides),
        detected_display,
    })
}

#[tauri::command]
pub fn set_playback_preferences(
    policy: String,
    resolution_override: Option<String>,
    hdr_override: Option<String>,
) -> Result<(), String> {
    let policy = crate::selection::PlaybackSourcePolicy::parse(&policy)?;
    let resolution = resolution_override
        .as_deref()
        .map(ResolutionOverride::parse)
        .transpose()?;
    let hdr = hdr_override.as_deref().map(HdrOverride::parse).transpose()?;
    config::update(move |cfg| {
        cfg.playback_source_policy =
            (policy != crate::selection::PlaybackSourcePolicy::Best)
                .then(|| policy.as_str().to_string());
        cfg.playback_display_resolution =
            resolution.map(|value| value.as_str().to_string());
        cfg.playback_display_hdr = hdr.map(|value| value.as_str().to_string());
        Ok(())
    })
}

/// Install mpv from inside the app. On Windows we assess the CPU and download a
/// matching prebuilt mpv. On macOS/Linux we run the concrete package-manager
/// method detected for this machine. Returns refreshed mpv status so the UI can
/// clear the prompt.
#[tauri::command]
pub async fn install_mpv() -> Result<MpvInfo, String> {
    #[cfg(target_os = "windows")]
    install_mpv_windows().await?;
    #[cfg(not(target_os = "windows"))]
    tauri::async_runtime::spawn_blocking(run_mpv_installer)
        .await
        .map_err(|e| format!("installer task failed: {e}"))??;
    check_mpv()
}

/// Community Windows mpv builds, in two microarchitecture levels:
/// <https://github.com/zhongfly/mpv-winbuild> (a standard source linked from the
/// mpv wiki). `mpv-x86_64-v3-*` targets x86-64-v3 (AVX2/FMA/BMI2 — Haswell and
/// newer); `mpv-x86_64-*` is the baseline build that runs on any 64-bit CPU.
#[cfg(target_os = "windows")]
const MPV_RELEASE_API: &str = "https://api.github.com/repos/zhongfly/mpv-winbuild/releases/latest";

/// True if this CPU implements the x86-64-v3 feature level the "v3" mpv build
/// needs. AVX2/FMA/BMI2 all arrived together with Haswell, so requiring them
/// keeps us from installing a v3 build that would crash (illegal instruction) on
/// an older CPU — the exact failure that makes a v3 build play nothing.
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn cpu_supports_v3() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
        && std::arch::is_x86_feature_detected!("fma")
        && std::arch::is_x86_feature_detected!("bmi2")
}
/// Non-x86_64 Windows (e.g. ARM): no x86 v3 build applies — use the baseline.
#[cfg(all(target_os = "windows", not(target_arch = "x86_64")))]
fn cpu_supports_v3() -> bool {
    false
}

#[cfg(target_os = "windows")]
async fn install_mpv_windows() -> Result<(), String> {
    let want_v3 = cpu_supports_v3();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("couldn't create an HTTP client: {e}"))?;

    // 1. Find the asset matching this CPU in the latest release.
    let release: serde_json::Value = client
        .get(MPV_RELEASE_API)
        .header("User-Agent", "vela")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("couldn't reach GitHub to find an mpv build: {e}"))?
        .error_for_status()
        .map_err(|e| format!("GitHub returned an error finding an mpv build: {e}"))?
        .json()
        .await
        .map_err(|e| format!("couldn't read the mpv release info: {e}"))?;

    let (asset_name, asset_url) = release
        .get("assets")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let name = a.get("name")?.as_str()?.to_string();
            let url = a.get("browser_download_url")?.as_str()?.to_string();
            Some((name, url))
        })
        .find(|(name, _)| {
            name.ends_with(".7z")
                && name.starts_with("mpv-x86_64-")
                && name.contains("-v3-") == want_v3
        })
        .ok_or_else(|| {
            format!(
                "couldn't find a {} mpv build in the latest release",
                if want_v3 { "v3 (AVX2)" } else { "baseline" }
            )
        })?;

    // 2. Download the archive.
    let bytes = client
        .get(&asset_url)
        .header("User-Agent", "vela")
        .send()
        .await
        .map_err(|e| format!("couldn't download mpv: {e}"))?
        .error_for_status()
        .map_err(|e| format!("mpv download failed: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("couldn't read the mpv download: {e}"))?;

    // 3. Extract to %LOCALAPPDATA%\Programs\mpv (a per-user location our discovery
    //    already probes), and record the resulting path. Blocking fs/extraction
    //    work runs off the async runtime.
    let local = std::env::var("LOCALAPPDATA")
        .map_err(|_| "couldn't locate %LOCALAPPDATA% to install mpv".to_string())?;
    let dest = std::path::PathBuf::from(local).join(r"Programs\mpv");
    let archive = std::env::temp_dir().join(&asset_name);

    let dest2 = dest.clone();
    let exe = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        std::fs::write(&archive, &bytes)
            .map_err(|e| format!("couldn't save the mpv download: {e}"))?;
        let res = extract_7z(&archive, &dest2);
        let _ = std::fs::remove_file(&archive); // best-effort temp cleanup
        res?;
        let exe = dest2.join("mpv.exe");
        if !crate::player::external::mpv_usable(&exe.to_string_lossy()) {
            return Err("mpv was installed but doesn't run on this PC.".to_string());
        }
        Ok(exe.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| format!("install task failed: {e}"))??;

    // 4. Point the config at the freshly installed mpv so it's used immediately
    //    and shown in Settings.
    config::update(move |cfg| {
        cfg.mpv_path = Some(exe);
        Ok(())
    })?;
    Ok(())
}

/// Extract a `.7z` archive into `dest` using the OS `tar` (libarchive, bundled
/// with Windows 10 1803+), which reads 7-Zip archives. The community mpv archives
/// lay `mpv.exe` out at the archive root, so this drops it straight into `dest`.
#[cfg(target_os = "windows")]
fn extract_7z(archive: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dest)
        .map_err(|e| format!("couldn't create {}: {e}", dest.display()))?;
    let status = std::process::Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .map_err(|e| format!("couldn't run tar to extract mpv: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("couldn't extract the mpv archive.".to_string())
    }
}

#[cfg(not(target_os = "windows"))]
fn run_mpv_installer() -> Result<(), String> {
    let installer = mpv_command_installer().ok_or_else(|| {
        "No supported mpv installer was found on this system. Install mpv manually, or point Vela at an existing mpv in Settings -> mpv.".to_string()
    })?;
    run_command_installer(installer)
}

#[cfg(not(target_os = "windows"))]
fn run_command_installer(installer: CommandInstaller) -> Result<(), String> {
    let out = Command::new(&installer.program)
        .args(&installer.args)
        .output()
        .map_err(|e| format!("couldn't launch {}: {e}", installer.display_command))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} failed:\n{}",
            installer.display_command,
            command_output(&out)
        ))
    }
}

#[cfg(not(target_os = "windows"))]
fn command_output(out: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    match (stderr.is_empty(), stdout.is_empty()) {
        (false, false) => format!("{stderr}\n{stdout}"),
        (false, true) => stderr,
        (true, false) => stdout,
        (true, true) => format!("process exited with status {}", out.status),
    }
}

/// Open a URL in the user's default browser. Restricted to http(s) so a stray
/// invoke can't launch arbitrary local handlers.
#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("refusing to open a non-http(s) URL".into());
    }
    open_external(&url)
}

#[cfg(target_os = "macos")]
fn open_external(url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
#[cfg(target_os = "windows")]
fn open_external(url: &str) -> Result<(), String> {
    // rundll32 takes the URL as a single argument, avoiding cmd's `&`/`#` parsing.
    std::process::Command::new("rundll32")
        .arg("url.dll,FileProtocolHandler")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
#[cfg(all(unix, not(target_os = "macos")))]
fn open_external(url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Percent-encode a value for use in the plex.tv auth URL.
fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn plex_link_url(code: &str) -> String {
    format!("https://plex.tv/link/?pin={}", enc(code))
}

fn server_choices(servers: &[PlexServer]) -> Vec<PlexServerChoiceDto> {
    servers
        .iter()
        .map(|server| PlexServerChoiceDto {
            machine_identifier: server.machine_identifier.clone(),
            name: server.name.clone(),
        })
        .collect()
}

fn server_for_machine<'a>(
    servers: &'a [PlexServer],
    machine_identifier: &str,
) -> Result<&'a PlexServer, String> {
    servers
        .iter()
        .find(|server| server.machine_identifier == machine_identifier)
        .ok_or_else(|| "that Plex server is not part of this link session".to_string())
}

enum ReachableServerDecision {
    Connect(PlexServer),
    Choose(Vec<PlexServer>),
}

fn decide_reachable_servers(mut servers: Vec<PlexServer>) -> Result<ReachableServerDecision, String> {
    match servers.len() {
        0 => Err("No reachable direct HTTPS Plex server was found. Check Plex Remote Access or connect to the server's network; Plex Relay is not used for HDR playback.".to_string()),
        1 => Ok(ReachableServerDecision::Connect(servers.remove(0))),
        _ => Ok(ReachableServerDecision::Choose(servers)),
    }
}

fn prune_link_sessions(sessions: &mut PlexLinkSessions, now: Instant) {
    sessions.retain(|_, session| {
        now.saturating_duration_since(session.created_at()) <= PLEX_LINK_SESSION_TTL
    });
}

fn insert_link_session(sessions: &mut PlexLinkSessions, pin_id: String, session: PlexLinkSession) {
    prune_link_sessions(sessions, Instant::now());
    if !sessions.contains_key(&pin_id) && sessions.len() >= MAX_PLEX_LINK_SESSIONS {
        if let Some(oldest) = sessions
            .iter()
            .min_by_key(|(_, session)| session.created_at())
            .map(|(id, _)| id.clone())
        {
            sessions.remove(&oldest);
        }
    }
    sessions.insert(pin_id, session);
}

fn plex_source_config(
    token: String,
    client_identifier: String,
    server: &PlexServer,
) -> Result<SourceConfig, String> {
    if server.machine_identifier.trim().is_empty() {
        return Err("Plex server did not report a stable machine identifier".to_string());
    }
    if server.scheme != "https" || server.relay {
        return Err("Plex linking requires a direct HTTPS server connection".to_string());
    }
    let mut library = PlexLibrary::new(token.clone(), client_identifier.clone());
    library.set_server(server.clone());
    let base_url = library
        .server_base()
        .ok_or_else(|| "Plex server did not report a usable endpoint".to_string())?;
    Ok(SourceConfig {
        id: format!("plex-{}", uuid::Uuid::new_v4()),
        kind: "plex".to_string(),
        name: if server.name.trim().is_empty() {
            "Plex".to_string()
        } else {
            server.name.clone()
        },
        base_url,
        access_token: Some(token),
        api_key: None,
        user_id: None,
        device_id: Some(client_identifier),
        machine_identifier: Some(server.machine_identifier.clone()),
    })
}

async fn connect_plex_source(
    state: &AppState,
    token: String,
    client_identifier: String,
    server: &PlexServer,
) -> Result<SourceDto, String> {
    let cfg = plex_source_config(token, client_identifier, server)?;
    let source = plex::build_source(&cfg)?;
    let dto = SourceDto {
        id: source.id(),
        name: source.name(),
        kind: source.kind().to_string(),
    };

    let _source_guard = state.source_lock.lock().await;
    config_store(move || {
        connections::update(move |stored| stored.upsert(cfg))
    })
    .await
    .map_err(|error| format!("authenticated but failed to save config: {error}"))?;
    state.registry.lock().await.upsert(source);
    Ok(dto)
}

/// Poll a pending PIN. Authorization remains backend-only: once plex.tv issues
/// a token, this command either connects the sole reachable physical server or
/// keeps the credentials in an expiring in-memory session while the UI chooses
/// among several server names.
#[tauri::command]
pub async fn link_poll(
    pin_id: String,
    client_identifier: String,
    state: State<'_, AppState>,
) -> Result<LinkPollDto, String> {
    crate::durable::ensure_commands_ready()?;
    {
        let mut sessions = state.plex_link_sessions.lock().await;
        prune_link_sessions(&mut sessions, Instant::now());
        if let Some(session) = sessions.get(&pin_id) {
            if session.client_identifier() != client_identifier {
                return Err("link session does not match this device".to_string());
            }
            return Ok(session.response());
        }
    }

    let client = plextv_client()?;
    let resp = client
        .get(format!("https://plex.tv/api/v2/pins/{}", pin_id))
        .header("X-Plex-Product", PRODUCT)
        .header("X-Plex-Version", VERSION)
        .header("X-Plex-Client-Identifier", &client_identifier)
        .header("Accept", "application/xml")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    // Distinguish a real failure from "still pending" so the UI doesn't poll
    // forever on an expired/rate-limited pin.
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("Link code expired — please restart linking.".into());
    }
    if resp.status().is_server_error() || resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(format!("plex.tv error while linking: {}", resp.status()));
    }
    if !resp.status().is_success() {
        return Err(format!("plex.tv error while linking: {}", resp.status()));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    let token = match attr(&body, "authToken") {
        Some(t) if !t.is_empty() => t,
        _ => return Ok(LinkPollDto::Pending), // 200 with no token yet
    };

    let library = PlexLibrary::new(token.clone(), client_identifier.clone());
    let discovered = library
        .discover_servers()
        .await
        .map_err(|error| format!("could not discover Plex servers: {error}"))?;
    let reachable = library
        .reachable_servers_by_machine(&discovered, false)
        .await;
    let reachable = match decide_reachable_servers(reachable)? {
        ReachableServerDecision::Connect(server) => {
            let source = connect_plex_source(
                &state,
                token,
                client_identifier.clone(),
                &server,
            )
            .await?;
            let response = LinkPollDto::Connected {
                source: source.clone(),
            };
            {
                let mut sessions = state.plex_link_sessions.lock().await;
                insert_link_session(
                    &mut sessions,
                    pin_id,
                    PlexLinkSession::Connected {
                        created_at: Instant::now(),
                        client_identifier,
                        source,
                    },
                );
            }
            return Ok(response);
        }
        ReachableServerDecision::Choose(servers) => servers,
    };

    let response = LinkPollDto::ChooseServer {
        servers: server_choices(&reachable),
    };
    {
        let mut sessions = state.plex_link_sessions.lock().await;
        insert_link_session(
            &mut sessions,
            pin_id,
            PlexLinkSession::ChooseServer {
                created_at: Instant::now(),
                client_identifier,
                token,
                servers: reachable,
            },
        );
    }
    Ok(response)
}

/// Complete a multi-server Plex link without ever sending its auth token to the
/// frontend. Removing the pending session before persistence makes a double
/// click one-shot; a persistence failure restores the same choice for retry.
#[tauri::command]
pub async fn link_select_server(
    pin_id: String,
    client_identifier: String,
    machine_identifier: String,
    state: State<'_, AppState>,
) -> Result<SourceDto, String> {
    crate::durable::ensure_commands_ready()?;
    let pending = {
        let mut sessions = state.plex_link_sessions.lock().await;
        prune_link_sessions(&mut sessions, Instant::now());
        let session = sessions
            .get(&pin_id)
            .ok_or_else(|| "Plex link session expired — please restart linking.".to_string())?;
        if session.client_identifier() != client_identifier {
            return Err("link session does not match this device".to_string());
        }
        if let PlexLinkSession::Connected { source, .. } = session {
            return Ok(source.clone());
        }
        let PlexLinkSession::ChooseServer { servers, .. } = session else {
            unreachable!();
        };
        server_for_machine(servers, &machine_identifier)?;
        sessions
            .remove(&pin_id)
            .expect("link session disappeared while locked")
    };

    let PlexLinkSession::ChooseServer {
        created_at,
        client_identifier,
        token,
        servers,
    } = pending
    else {
        unreachable!();
    };
    let server = server_for_machine(&servers, &machine_identifier)
        .cloned()
        .expect("selected server was validated while locked");

    match connect_plex_source(&state, token.clone(), client_identifier.clone(), &server).await {
        Ok(source) => {
            {
                let mut sessions = state.plex_link_sessions.lock().await;
                insert_link_session(
                    &mut sessions,
                    pin_id,
                    PlexLinkSession::Connected {
                        created_at: Instant::now(),
                        client_identifier,
                        source: source.clone(),
                    },
                );
            }
            Ok(source)
        }
        Err(error) => {
            {
                let mut sessions = state.plex_link_sessions.lock().await;
                insert_link_session(
                    &mut sessions,
                    pin_id,
                    PlexLinkSession::ChooseServer {
                        created_at,
                        client_identifier,
                        token,
                        servers,
                    },
                );
            }
            Err(error)
        }
    }
}

// ---- library browsing ----------------------------------------------------

/// Aggregate hubs across the selected source(s). If a source errors (e.g. a
/// stale server it can't recover), it's skipped rather than failing the whole
/// home screen; an error only surfaces if every selected source fails.
#[tauri::command]
pub async fn get_hubs(
    source_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<HubDto>, String> {
    let sources = state
        .registry
        .lock()
        .await
        .selected(source_id.as_deref())?;
    aggregate(sources, true, |s| async move { s.hubs().await }).await
}

#[tauri::command]
pub async fn get_sections(
    source_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<SectionDto>, String> {
    let sources = state
        .registry
        .lock()
        .await
        .selected(source_id.as_deref())?;
    let mut sections = aggregate(sources, true, |s| async move { s.sections().await }).await?;
    // Stamp each library's persisted sort preference (sources construct
    // `sort: None`). Fail-closed on the value: a stale or hand-edited entry
    // that isn't in the whitelist is ignored, not surfaced.
    let cfg =
        config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    for s in &mut sections {
        s.sort = cfg.section_sorts.get(&s.key).cloned();
    }
    Ok(sections)
}

/// Persist a library's sort preference (`section_sorts`); the next
/// `get_sections` hands it back on the SectionDto and the frontend applies
/// it when the library is opened.
#[tauri::command]
pub async fn set_section_sort(section_key: String, sort: String) -> Result<(), String> {
    if !ALLOWED_SORTS.contains(&sort.as_str()) {
        return Err("unknown sort".into());
    }
    if section_key.is_empty() || section_key.len() > 512 {
        return Err("bad section key".into());
    }
    config::update(move |cfg| {
        cfg.section_sorts.insert(section_key, sort);
        Ok(())
    })
}

/// Ask a section's backend server to rescan that library for new files.
/// Routed by the namespaced section key; the registry lock is released
/// before the (network) call. Local-family sources reject with a friendly
/// error (their listings re-index on ordinary refresh).
#[tauri::command]
pub async fn scan_section(
    section_key: String,
    provenance: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    // `provenance` is the section's own, handed straight back from the list the
    // caller is holding — the source decides what it proves (see
    // `SectionDto::provenance`). Not a trust boundary: the user may scan any
    // library they can already see. It exists so a source whose keys are
    // server-local can refuse to act on a key it no longer issues.
    let (src, raw) = state.registry.lock().await.route(&section_key)?;
    src.scan_library(&raw, provenance.as_deref()).await
}

#[tauri::command]
pub async fn get_items(
    section_key: String,
    section_type: String,
    sort: Option<String>,
    start: usize,
    size: usize,
    state: State<'_, AppState>,
) -> Result<Vec<ItemDto>, String> {
    validate_section_type(&section_type)?;
    let sort = validate_sort(sort)?;
    let size = clamp_page_size(size);
    // A section key is source-namespaced, so route by its prefix.
    let (src, raw) = state.registry.lock().await.route(&section_key)?;
    src.items(&raw, &section_type, sort.as_deref(), start, size)
        .await
}

/// Merged listing for the All view's consolidated Library: every section of
/// `section_type` across every source contributes, sorted and windowed here.
/// Paging is stateless-but-exact: each section supplies its first
/// `start+size` items (already source-sorted), so the merged window is
/// correct; cost grows with scroll depth, acceptable at library scale.
/// No dedup yet — that's the rework's Phase C.
/// The materialized merged listing pages are served from. Pagination over a
/// dynamically re-fetched, deduped, re-sorted union is unstable by
/// construction (review rounds 1–2: titles can be skipped forever or
/// duplicated across pages whenever a deeper fetch re-orders the union), so
/// the listing is built once, in full, and continuation pages window this
/// immutable snapshot.
pub struct MergedSnapshot {
    pub section_type: String,
    pub sort: String,
    pub items: Vec<ItemDto>,
}

/// Immutable page source for one merged show/season drill. The fingerprint
/// includes the parent identity and every source-specific parent key, so a
/// continuation page cannot accidentally window a different hierarchy after
/// navigation or source availability changes.
pub struct MergedChildrenSnapshot {
    pub fingerprint: String,
    pub items: Vec<ItemDto>,
}

fn merged_sort_available(sort: &str) -> bool {
    matches!(
        sort.split_once(':'),
        Some((
            "titleSort" | "year" | "originallyAvailableAt" | "addedAt" | "lastViewedAt",
            "asc" | "desc"
        ))
    )
}

#[tauri::command]
pub async fn get_type_listing(
    section_type: String,
    sort: Option<String>,
    start: usize,
    size: usize,
    state: State<'_, AppState>,
) -> Result<Vec<ItemDto>, String> {
    validate_section_type(&section_type)?;
    // Merged ordering can only honor fields items carry on the DTO across
    // sources: title, year (= release date at year granularity), added-at, and
    // last-played. `rating` has no DTO field, so it stays per-source (server-side)
    // only. A source that doesn't populate a field sorts last for that key.
    let sort = validate_sort(sort)?.unwrap_or_else(|| "titleSort:asc".to_string());
    if !merged_sort_available(&sort) {
        return Err("that sort isn't available in the combined view".into());
    }
    let size = clamp_page_size(size);

    // Continuation pages (start > 0) must window the same immutable snapshot
    // the listing started with; entering a listing (start == 0) rebuilds.
    if start > 0 {
        let snap = state.merged_snapshot.lock().await;
        if let Some(s) = snap
            .as_ref()
            .filter(|s| s.section_type == section_type && s.sort == sort)
        {
            return Ok(s.items.iter().skip(start).take(size).cloned().collect());
        }
        // No matching snapshot (e.g. app restarted mid-scroll): fall through
        // and rebuild — the windowed result is still correct, merely fresher.
    }

    let sources = state.registry.lock().await.selected(None)?;
    // source id → kind, for the default playback ranking of merged backings.
    let kinds: std::collections::HashMap<String, &'static str> =
        sources.iter().map(|s| (s.id(), s.kind())).collect();
    // Owner's per-title source choices (set via the card's context menu).
    let overrides = config::load_config()
        .map_err(|_| "could not read Vela settings".to_string())?
        .merged_overrides;
    // Collect the contributing sections once; a failing source drops out
    // rather than failing the whole view, matching aggregate()'s stance —
    // but TOTAL failure surfaces as an error, not an empty library (rev-4).
    let mut section_refs: Vec<(std::sync::Arc<dyn crate::source::MediaSource>, String)> =
        Vec::new();
    let mut sections_err: Option<String> = None;
    for src in &sources {
        let sections = match src.sections().await {
            Ok(s) => s,
            Err(e) => {
                sections_err = Some(e);
                continue;
            }
        };
        for sec in sections
            .into_iter()
            .filter(|s| s.section_type == section_type)
        {
            let raw = sec
                .key
                .split_once(':')
                .map(|(_, r)| r.to_string())
                .unwrap_or(sec.key);
            section_refs.push((src.clone(), raw));
        }
    }
    if section_refs.is_empty() {
        if let Some(e) = sections_err {
            // Nothing contributed AND something failed: report it rather
            // than rendering a blank library.
            return Err(e);
        }
        // No sections of this type anywhere: legitimately empty.
    }
    let deduped = fetch_all_merged(&section_refs, &section_type, &sort).await?;
    let ranked = rank_backings(deduped, &kinds, &overrides);
    let items = merge_sort_page(ranked, &sort, 0, usize::MAX);
    let page = items.iter().skip(start).take(size).cloned().collect();
    *state.merged_snapshot.lock().await = Some(MergedSnapshot {
        section_type,
        sort,
        items,
    });
    Ok(page)
}

/// Fetch EVERY item of the type across the given sections: per-section depth
/// doubles until no section returns a full window (`!any_full` — nothing
/// more exists anywhere), then the union is deduped. There is deliberately
/// no early stop and no depth cap: any count-based stop leaves the window's
/// contents unstable across pages (review rounds 1–2), and a cap recreates
/// the paging cliff at its own depth. The full-library fetch cost is paid
/// once per listing entry and amortized by the snapshot above.
async fn fetch_all_merged(
    section_refs: &[(std::sync::Arc<dyn crate::source::MediaSource>, String)],
    section_type: &str,
    sort: &str,
) -> Result<Vec<ItemDto>, String> {
    // Start deep enough that typical libraries resolve in one round trip.
    let mut depth: usize = 512;
    loop {
        let mut merged: Vec<ItemDto> = Vec::new();
        // Whether any section returned a full window — i.e. deepening could
        // still surface more items somewhere.
        let mut any_full = false;
        // A partially failing view stays useful, but when EVERY section
        // failed the caller gets the error, not an empty library (rev-4).
        let mut any_ok = section_refs.is_empty();
        let mut last_err: Option<String> = None;
        for (src, raw) in section_refs {
            match src.items(raw, section_type, Some(sort), 0, depth).await {
                Ok(items) => {
                    any_ok = true;
                    any_full |= items.len() >= depth;
                    merged.extend(items);
                }
                Err(e) => last_err = Some(e),
            }
        }
        if !any_full {
            return if any_ok {
                Ok(dedup_across_sources(merged))
            } else {
                Err(last_err.unwrap_or_else(|| "no sources available".into()))
            };
        }
        depth = depth.saturating_mul(2);
    }
}

/// Stable display-face preference for merged titles. Actual playback source
/// and version selection happens at `play_by_key` under the persisted policy;
/// this legacy kind order only chooses an immediately routable card identity.
fn kind_rank(kind: &str) -> u8 {
    match kind {
        "plex" => 0,
        "jellyfin" | "emby" => 1,
        _ => 2,
    }
}

/// Detail-surface preference for merged titles: the metadata-richest backing
/// first. Also a policy constant; independent of the per-title play override
/// (an override moves playback only — detail routing must not follow it).
fn detail_rank(kind: &str) -> u8 {
    match kind {
        "plex" => 0,
        "jellyfin" | "emby" => 1,
        _ => 2,
    }
}

/// Stable identity a per-title override persists under: the first provider
/// id (sorted, so the same set always yields the same key), else the
/// normalized title + year.
fn canonical_id_of(item: &ItemDto) -> String {
    if let Some(id) = item.provider_ids.iter().min() {
        return id.clone();
    }
    let norm: String = item
        .title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    match item.year {
        Some(y) => format!("title:{norm}|{y}"),
        None => format!("title:{norm}|"),
    }
}

/// A set of children may shrink when one source is temporarily unreachable.
/// Each surviving copy still tells us which server the owner chose.
fn override_keys(item: &ItemDto) -> Vec<String> {
    if let Some(kind @ ("episode" | "season")) = item.media_type.as_deref() {
        return item
            .backing
            .iter()
            .flatten()
            .map(|copy| config::child_override_key(kind, &copy.rating_key))
            .collect();
    }
    item.canonical_id.iter().cloned().collect()
}

fn saved_source<'a>(
    item: &ItemDto,
    overrides: &'a HashMap<String, String>,
) -> Result<Option<&'a str>, &'static str> {
    let mut source = None;
    for key in override_keys(item) {
        if let Some(choice) = overrides.get(&key) {
            if source.is_some_and(|prior| prior != choice.as_str()) {
                return Err("Saved sources disagree. Use Play Version to choose a server.");
            }
            source = Some(choice.as_str());
        }
    }
    Ok(source)
}

fn update_saved_source(
    overrides: &mut HashMap<String, String>,
    keys: Vec<String>,
    choice: Option<&str>,
) {
    for key in keys {
        if let Some(source) = choice {
            overrides.insert(key, source.to_owned());
        } else {
            overrides.remove(&key);
        }
    }
}

/// Order each merged entry's backing list — owner override first, then the
/// stable display-face ranking — and keep its namespaced face identity valid.
/// The play boundary probes every backing and independently applies Best,
/// Compatible, Fastest, or Ask.
fn rank_backings(
    mut groups: Vec<ItemDto>,
    kinds: &std::collections::HashMap<String, &'static str>,
    overrides: &std::collections::HashMap<String, String>,
) -> Vec<ItemDto> {
    for group in &mut groups {
        if group.canonical_id.is_none() {
            group.canonical_id = Some(canonical_id_of(group));
        }
        // A conflict still leaves the item browsable. Automatic playback
        // reports the conflict, and Play Version can resolve it.
        let override_sid = saved_source(group, overrides).ok().flatten();
        let Some(backing) = group.backing.as_mut() else {
            continue;
        };
        backing.sort_by_key(|b| {
            let overridden = Some(b.source_id.as_str()) == override_sid;
            let rank = kinds.get(&b.source_id).map(|k| kind_rank(k)).unwrap_or(4);
            (!overridden, rank)
        });
        if let Some(face) = backing.first() {
            group.rating_key = face.rating_key.clone();
            group.source_id = face.source_id.clone();
            group.parent_rating_key = face.parent_rating_key.clone();
            group.grandparent_rating_key = face.grandparent_rating_key.clone();
        }
        // Watched-state actions can't route to a local-family face (those
        // sources have no watch state); point them at the first server
        // backing instead (rev-3). Absent when the face itself can take them.
        group.watch_key = backing
            .iter()
            .find(|b| {
                matches!(
                    kinds.get(&b.source_id).copied(),
                    Some("plex" | "jellyfin" | "emby")
                )
            })
            .map(|b| b.rating_key.clone())
            .filter(|k| *k != group.rating_key);
        // The detail surface (and a merged show's children drill) routes to
        // the metadata-richest backing (idv-2/idv-6). Computed by its own
        // rank — the post-sort backing order is play order, which does NOT
        // put the richest first. Absent when it equals the play identity.
        group.detail_key = backing
            .iter()
            .min_by_key(|b| {
                kinds
                    .get(&b.source_id)
                    .map(|k| detail_rank(k))
                    .unwrap_or(u8::MAX)
            })
            .map(|b| b.rating_key.clone())
            .filter(|k| *k != group.rating_key);
    }
    groups
}

/// Persist (or clear, with `source_id: None`) the owner's preferred playback
/// source for a merged title.
#[tauri::command]
pub async fn set_merged_override(
    canonical_id: String,
    source_id: Option<String>,
    child: Option<ItemDto>,
) -> Result<(), String> {
    let keys = if let Some(item) = child {
        if !matches!(item.media_type.as_deref(), Some("season" | "episode"))
            || item.canonical_id.as_deref() != Some(&canonical_id)
        {
            return Err("invalid merged child".into());
        }
        override_keys(&item)
    } else {
        vec![canonical_id]
    };
    config::update(move |cfg| {
        update_saved_source(&mut cfg.merged_overrides, keys, source_id.as_deref());
        Ok(())
    })
}

/// Rank a watch state for merged adoption: finished > in-progress (deeper
/// offset wins the tie) > known-unwatched > unknown. Local-family items are
/// unknown (`played: None`), so any server-reported state outranks them.
/// First-Some-wins was order-dependent and hid real progress (rev-5).
fn watch_rank(played: Option<bool>, offset: Option<u64>) -> (u8, u64) {
    match (played, offset) {
        (Some(true), _) => (3, 0),
        (_, Some(o)) if o > 0 => (2, o),
        (Some(false), _) => (1, 0),
        _ => (0, 0),
    }
}

/// Collapse the same title carried by several sources into one entry backed
/// by all of them (rework Phase C). Identity: any shared provider id
/// ("imdb:tt…"), else normalized title + exact year (a missing year only
/// matches another missing year, so remakes and unparsed files don't
/// false-merge). Display fields come from the richest backing — an entry
/// with server metadata (summary + artwork) replaces a bare filename parse —
/// and watch state comes from the first backing that reports any.
fn dedup_across_sources(items: Vec<ItemDto>) -> Vec<ItemDto> {
    use std::collections::HashMap;
    let mut groups: Vec<ItemDto> = Vec::new();
    let mut by_provider: HashMap<String, usize> = HashMap::new();
    let mut by_title: HashMap<String, usize> = HashMap::new();

    fn title_key(item: &ItemDto) -> String {
        let norm: String = item
            .title
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        format!("{norm}|{:?}", item.year)
    }
    fn richer(candidate: &ItemDto, current: &ItemDto) -> bool {
        let score = |i: &ItemDto| {
            i.summary.is_some() as u8 + i.poster.is_some() as u8 + i.year.is_some() as u8
        };
        score(candidate) > score(current)
    }

    for item in items {
        let tkey = title_key(&item);
        let hit = item
            .provider_ids
            .iter()
            .find_map(|p| by_provider.get(p).copied())
            .or_else(|| by_title.get(&tkey).copied())
            // Dedup is a cross-source merge only: a colliding item from a
            // source already backing the group stays its own card (rev-2 —
            // same-source versions must remain individually reachable, and
            // duplicate source_ids would make the backing list ambiguous).
            .filter(|gi| {
                groups[*gi]
                    .backing
                    .as_ref()
                    .is_none_or(|b| b.iter().all(|r| r.source_id != item.source_id))
            });
        match hit {
            Some(gi) => {
                for p in &item.provider_ids {
                    by_provider.entry(p.clone()).or_insert(gi);
                }
                by_title.entry(tkey).or_insert(gi);
                let group = &mut groups[gi];
                let backing = group.backing.get_or_insert_with(Vec::new);
                let item_ref = crate::source::backing_ref_of(&item);
                if !backing.contains(&item_ref) {
                    backing.push(item_ref.clone());
                }
                // Adopt the most-progressed watch state across backings
                // before a possible display swap (rev-5).
                if watch_rank(item.played, item.view_offset_ms)
                    > watch_rank(group.played, group.view_offset_ms)
                {
                    group.played = item.played;
                    group.view_offset_ms = item.view_offset_ms;
                }
                // Adopt the most-recent added/last-played across backings so the
                // merged card sorts correctly even when the face backing (e.g. a
                // Jellyfin/local item that doesn't populate these) isn't the one
                // carrying the timestamp. `Option::max` prefers Some over None and
                // the larger ms (sorting slice 3).
                group.added_at_ms = group.added_at_ms.max(item.added_at_ms);
                group.last_watched_at_ms = group.last_watched_at_ms.max(item.last_watched_at_ms);
                if richer(&item, group) {
                    // The richer entry becomes the face (and default play
                    // target): move it to the front of the backing list and
                    // take its display fields, keeping the accumulated
                    // backing/provider state and any adopted watch state.
                    let keep_backing = group.backing.take();
                    let keep_played = group.played.take();
                    let keep_offset = group.view_offset_ms.take();
                    // The accumulated max already folds in the new face's own
                    // timestamps (adopted just above), so it must survive the swap.
                    let keep_added = group.added_at_ms.take();
                    let keep_last_watched = group.last_watched_at_ms.take();
                    let mut ids = std::mem::take(&mut group.provider_ids);
                    for p in &item.provider_ids {
                        if !ids.contains(p) {
                            ids.push(p.clone());
                        }
                    }
                    *group = item;
                    group.provider_ids = ids;
                    group.backing = keep_backing.map(|mut b| {
                        b.retain(|r| *r != item_ref);
                        b.insert(0, item_ref.clone());
                        b
                    });
                    // `keep_*` already holds the most-progressed state seen
                    // (the adopt above ran first); restore it if it outranks
                    // the new face's own state (rev-5).
                    if watch_rank(keep_played, keep_offset)
                        > watch_rank(group.played, group.view_offset_ms)
                    {
                        group.played = keep_played;
                        group.view_offset_ms = keep_offset;
                    }
                    // Restore the accumulated timestamps (they already include the
                    // new face's own values, so this never loses data).
                    group.added_at_ms = keep_added;
                    group.last_watched_at_ms = keep_last_watched;
                } else {
                    for p in &item.provider_ids {
                        if !group.provider_ids.contains(p) {
                            group.provider_ids.push(p.clone());
                        }
                    }
                }
            }
            None => {
                let gi = groups.len();
                for p in &item.provider_ids {
                    by_provider.insert(p.clone(), gi);
                }
                by_title.insert(tkey, gi);
                let mut group = item;
                group.backing = Some(vec![crate::source::backing_ref_of(&group)]);
                groups.push(group);
            }
        }
    }
    groups
}

fn compare_optional_missing_last<T: Ord>(
    left: &Option<T>,
    right: &Option<T>,
    ascending: bool,
) -> std::cmp::Ordering {
    match (left, right) {
        (Some(left), Some(right)) if ascending => left.cmp(right),
        (Some(left), Some(right)) => right.cmp(left),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// Order the merged union and cut the requested window. Title comparisons
/// fold case; optional values stay last in both directions and equal primary
/// values use title ascending. (Plex's per-source titleSort strips leading
/// articles; the merged re-sort uses the display title, a small known
/// divergence.)
fn merge_sort_page(mut items: Vec<ItemDto>, sort: &str, start: usize, size: usize) -> Vec<ItemDto> {
    let title = |i: &ItemDto| i.title.to_lowercase();
    let (field, direction) = sort.split_once(':').unwrap_or(("titleSort", "asc"));
    let ascending = direction == "asc";
    match field {
        "titleSort" => {
            items.sort_by(|a, b| {
                let order = title(a).cmp(&title(b));
                if ascending { order } else { order.reverse() }
            });
        }
        // Release date == year granularity in the merged DTO.
        "year" | "originallyAvailableAt" => {
            items.sort_by(|a, b| {
                compare_optional_missing_last(&a.year, &b.year, ascending)
                    .then_with(|| title(a).cmp(&title(b)))
            });
        }
        "addedAt" => {
            items.sort_by(|a, b| {
                compare_optional_missing_last(&a.added_at_ms, &b.added_at_ms, ascending)
                    .then_with(|| title(a).cmp(&title(b)))
            });
        }
        "lastViewedAt" => {
            items.sort_by(|a, b| {
                compare_optional_missing_last(
                    &a.last_watched_at_ms,
                    &b.last_watched_at_ms,
                    ascending,
                )
                .then_with(|| title(a).cmp(&title(b)))
            });
        }
        _ => items.sort_by_key(|i| i.title.to_lowercase()),
    }
    items.into_iter().skip(start).take(size).collect()
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn item(title: &str, year: Option<u32>, source: &str) -> ItemDto {
        ItemDto {
            rating_key: format!("{source}:{title}"),
            title: title.into(),
            year,
            summary: None,
            duration_ms: None,
            media_type: Some("movie".into()),
            poster: None,
            series_poster: None,
            backdrop: None,
            view_offset_ms: None,
            played: None,
            last_watched_at_ms: None,
            added_at_ms: None,
            index: None,
            parent_index: None,
            grandparent_title: None,
            parent_title: None,
            parent_rating_key: None,
            grandparent_rating_key: None,
            provider_ids: vec![],
            backing: None,
            canonical_id: None,
            watch_key: None,
            detail_key: None,
            source_id: source.into(),
        }
    }

    #[test]
    fn merged_page_sorts_title_case_folded_in_both_directions() {
        let make = || {
            vec![
                item("delta", Some(2020), "plex"),
                item("Alpha", Some(2021), "plex"),
                item("charlie", Some(2019), "jf-1"),
                item("Bravo", Some(2022), "jf-1"),
            ]
        };
        let asc = merge_sort_page(make(), "titleSort:asc", 0, 10);
        let desc = merge_sort_page(make(), "titleSort:desc", 0, 10);
        assert_eq!(
            asc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["Alpha", "Bravo", "charlie", "delta"]
        );
        assert_eq!(
            desc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["delta", "charlie", "Bravo", "Alpha"]
        );
    }

    #[test]
    fn merged_page_windows_after_sorting() {
        let merged = vec![
            item("c", None, "a"),
            item("a", None, "a"),
            item("d", None, "b"),
            item("b", None, "b"),
        ];
        let page = merge_sort_page(merged, "titleSort:asc", 1, 2);
        let titles: Vec<_> = page.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, vec!["b", "c"]);
    }

    #[test]
    fn merged_page_year_both_directions_keep_missing_last_and_title_ties_ascending() {
        let make = || {
            vec![
                item("older", Some(1999), "a"),
                item("z-new", Some(2024), "b"),
                item("a-new", Some(2024), "a"),
                item("undated", None, "b"),
            ]
        };
        let asc = merge_sort_page(make(), "year:asc", 0, 10);
        let desc = merge_sort_page(make(), "year:desc", 0, 10);
        assert_eq!(
            asc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["older", "a-new", "z-new", "undated"]
        );
        assert_eq!(
            desc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["a-new", "z-new", "older", "undated"]
        );
    }

    #[test]
    fn merged_release_date_matches_year_in_both_directions() {
        let mk = || {
            vec![
                item("old", Some(1999), "a"),
                item("new", Some(2024), "b"),
                item("undated", None, "a"),
            ]
        };
        for direction in ["asc", "desc"] {
            let by_rel = merge_sort_page(
                mk(),
                &format!("originallyAvailableAt:{direction}"),
                0,
                10,
            );
            let by_year = merge_sort_page(mk(), &format!("year:{direction}"), 0, 10);
            assert_eq!(
                by_rel
                    .iter()
                    .map(|i| i.title.as_str())
                    .collect::<Vec<_>>(),
                by_year
                    .iter()
                    .map(|i| i.title.as_str())
                    .collect::<Vec<_>>(),
                "release date and year share merged year granularity for {direction}"
            );
        }
    }

    #[test]
    fn merged_added_at_both_directions_keep_missing_last() {
        let make = || {
            let mut older = item("older", None, "plex");
            older.added_at_ms = Some(200);
            let mut newer = item("newer", None, "jf-1");
            newer.added_at_ms = Some(500);
            let unknown = item("unknown", None, "plex");
            vec![older, newer, unknown]
        };
        let asc = merge_sort_page(make(), "addedAt:asc", 0, 10);
        let desc = merge_sort_page(make(), "addedAt:desc", 0, 10);
        assert_eq!(
            asc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["older", "newer", "unknown"]
        );
        assert_eq!(
            desc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["newer", "older", "unknown"]
        );
    }

    #[test]
    fn merged_last_played_both_directions_keep_missing_last() {
        let make = || {
            let mut older = item("watched-old", None, "plex");
            older.last_watched_at_ms = Some(100);
            let mut newer = item("watched-recent", None, "plex");
            newer.last_watched_at_ms = Some(900);
            let never = item("never", None, "jf-1");
            vec![older, newer, never]
        };
        let asc = merge_sort_page(make(), "lastViewedAt:asc", 0, 10);
        let desc = merge_sort_page(make(), "lastViewedAt:desc", 0, 10);
        assert_eq!(
            asc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["watched-old", "watched-recent", "never"]
        );
        assert_eq!(
            desc.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["watched-recent", "watched-old", "never"]
        );
    }

    fn with_ids(mut i: ItemDto, ids: &[&str]) -> ItemDto {
        i.provider_ids = ids.iter().map(|s| s.to_string()).collect();
        i
    }

    struct FakeItems {
        items: Vec<ItemDto>,
    }

    #[async_trait::async_trait]
    impl crate::source::MediaSource for FakeItems {
        fn id(&self) -> String {
            "fake".into()
        }
        fn name(&self) -> String {
            "Fake".into()
        }
        fn kind(&self) -> &'static str {
            "plex"
        }
        async fn sections(&self) -> Result<Vec<SectionDto>, String> {
            Ok(vec![])
        }
        async fn hubs(&self) -> Result<Vec<HubDto>, String> {
            Ok(vec![])
        }
        async fn items(
            &self,
            _key: &str,
            _ty: &str,
            _sort: Option<&str>,
            start: usize,
            size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Ok(self.items.iter().skip(start).take(size).cloned().collect())
        }
        async fn search(&self, _q: &str) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn children(
            &self,
            key: &str,
            start: usize,
            size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            assert_eq!(key, "season");
            Ok(self.items.iter().skip(start).take(size).cloned().collect())
        }
        async fn resolve_stream(
            &self,
            _k: &str,
            _d: Option<u64>,
            _m: bool,
            _q: &str,
        ) -> Result<crate::source::StreamResolution, String> {
            Err("fake source".into())
        }
    }

    struct FailingSource;

    #[async_trait::async_trait]
    impl crate::source::MediaSource for FailingSource {
        fn id(&self) -> String {
            "down".into()
        }
        fn name(&self) -> String {
            "Down".into()
        }
        fn kind(&self) -> &'static str {
            "plex"
        }
        async fn sections(&self) -> Result<Vec<SectionDto>, String> {
            Err("server offline".into())
        }
        async fn hubs(&self) -> Result<Vec<HubDto>, String> {
            Err("server offline".into())
        }
        async fn items(
            &self,
            _k: &str,
            _t: &str,
            _s: Option<&str>,
            _st: usize,
            _sz: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Err("server offline".into())
        }
        async fn search(&self, _q: &str) -> Result<Vec<ItemDto>, String> {
            Err("server offline".into())
        }
        async fn children(&self, _k: &str, _s: usize, _z: usize) -> Result<Vec<ItemDto>, String> {
            Err("server offline".into())
        }
        async fn resolve_stream(
            &self,
            _k: &str,
            _d: Option<u64>,
            _m: bool,
            _q: &str,
        ) -> Result<crate::source::StreamResolution, String> {
            Err("server offline".into())
        }
    }

    // rev-4 guard: when EVERY contributing section fails, the merged fetch
    // reports the failure instead of masquerading as an empty library; a
    // partially failing view still serves the healthy sources.
    #[test]
    fn merged_fetch_surfaces_total_failure_but_tolerates_partial() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();

        let all_down: Vec<(std::sync::Arc<dyn crate::source::MediaSource>, String)> =
            vec![(std::sync::Arc::new(FailingSource), "sec".into())];
        let err = rt
            .block_on(fetch_all_merged(&all_down, "movie", "titleSort:asc"))
            .expect_err("total failure must surface as an error");
        assert!(err.contains("offline"));

        let mixed: Vec<(std::sync::Arc<dyn crate::source::MediaSource>, String)> = vec![
            (std::sync::Arc::new(FailingSource), "sec".into()),
            (
                std::sync::Arc::new(FakeItems {
                    items: vec![item("Alpha", Some(2020), "fake")],
                }),
                "sec".into(),
            ),
        ];
        let out = rt
            .block_on(fetch_all_merged(&mixed, "movie", "titleSort:asc"))
            .expect("partial failure still serves healthy sources");
        assert_eq!(out.len(), 1);
    }

    // rev-1 guard: the merged fetch must be EXHAUSTIVE — every unique title
    // is present regardless of duplicates or section size, because pages
    // window an immutable snapshot of this result (any early stop makes
    // pagination skip or duplicate titles across pages; review rounds 1–2).
    #[test]
    fn merged_fetch_is_exhaustive_past_the_initial_depth() {
        // Two duplicates up front, then more items than the initial fetch
        // depth (512), so exhaustiveness requires actually deepening.
        let mut items = vec![
            with_ids(item("Alpha", Some(2020), "fake"), &["imdb:tt1"]),
            with_ids(item("Alpha copy", Some(2020), "fake"), &["imdb:tt1"]),
        ];
        for i in 0..600 {
            items.push(item(&format!("Title {i:04}"), Some(2000), "fake"));
        }
        let refs: Vec<(std::sync::Arc<dyn crate::source::MediaSource>, String)> =
            vec![(std::sync::Arc::new(FakeItems { items }), "sec".into())];
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let out = rt
            .block_on(fetch_all_merged(&refs, "movie", "titleSort:asc"))
            .expect("fetch succeeds");
        // 602: same-source versions stay separate cards (rev-2), and every
        // item past the initial depth must be present.
        assert_eq!(out.len(), 602, "every title must be fetched");
    }

    // The exhaustive loop must terminate once every section is exhausted
    // (!any_full). Same-source versions stay separate cards (rev-2), so all
    // three survive dedup.
    #[test]
    fn merged_fetch_terminates_when_everything_duplicates() {
        let items = vec![
            with_ids(item("Alpha", Some(2020), "fake"), &["imdb:tt1"]),
            with_ids(item("Alpha 4K", Some(2020), "fake"), &["imdb:tt1"]),
            with_ids(item("Alpha DC", Some(2020), "fake"), &["imdb:tt1"]),
        ];
        let refs: Vec<(std::sync::Arc<dyn crate::source::MediaSource>, String)> =
            vec![(std::sync::Arc::new(FakeItems { items }), "sec".into())];
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let out = rt
            .block_on(fetch_all_merged(&refs, "movie", "titleSort:asc"))
            .expect("fetch succeeds");
        assert_eq!(
            out.len(),
            3,
            "same-source versions all kept; loop terminates"
        );
    }

    #[test]
    fn dedup_merges_by_provider_id_despite_title_differences() {
        let a = with_ids(item("The Matrix", Some(1999), "plex"), &["imdb:tt0133093"]);
        let b = with_ids(
            item("Matrix, The", Some(1999), "jf"),
            &["imdb:tt0133093", "tmdb:603"],
        );
        let out = dedup_across_sources(vec![a, b]);
        assert_eq!(out.len(), 1);
        let backing = out[0].backing.as_ref().unwrap();
        assert_eq!(backing.len(), 2);
        // The union of provider ids is retained for later joins.
        assert!(out[0].provider_ids.contains(&"tmdb:603".to_string()));
    }

    #[test]
    fn dedup_adopts_timestamps_from_a_non_face_backing() {
        // The richer face (poster + summary) lacks added/last-played; a plainer
        // backing carries them. The merged card must adopt them or it sorts to
        // the bottom of Recently added / Recently played despite a backing
        // having the timestamp (sorting slice 3 review, finding 3).
        let mut backing = with_ids(item("Dune", Some(2021), "plex"), &["imdb:tt1"]);
        backing.added_at_ms = Some(500);
        backing.last_watched_at_ms = Some(900);
        let mut face = with_ids(item("Dune", Some(2021), "jf"), &["imdb:tt1"]);
        face.poster = Some("p.jpg".into());
        face.summary = Some("sand".into()); // richer → becomes the face
                                            // Backing seen first, then the richer face swaps in — the fragile path.
        let out = dedup_across_sources(vec![backing, face]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].added_at_ms, Some(500));
        assert_eq!(out[0].last_watched_at_ms, Some(900));
    }

    // rev-2 guard: same-source versions stay separate cards (dedup is a
    // cross-source merge only); other sources' copies still merge into the
    // first group.
    #[test]
    fn dedup_keeps_same_source_versions_as_separate_cards() {
        let mut a = item("Dune", Some(2021), "jf-1");
        a.rating_key = "jf-1:/dune.1080p.mkv".into();
        let mut b = item("Dune", Some(2021), "jf-1");
        b.rating_key = "jf-1:/dune.2160p.mkv".into();
        let mut c = item("Dune", Some(2021), "plex");
        c.rating_key = "plex:42".into();

        let out = dedup_across_sources(vec![a, b, c]);
        assert_eq!(
            out.len(),
            2,
            "two cards: merged cross-source + solo version"
        );
        let merged = out
            .iter()
            .find(|g| g.backing.as_ref().unwrap().len() == 2)
            .expect("cross-source merge must still happen");
        assert!(merged
            .backing
            .as_ref()
            .unwrap()
            .iter()
            .any(|r| r.source_id == "plex"));
        // Which of the two smb versions the plex copy attaches to is not
        // pinned; the guarantee is that the other stays its own card.
        let solo = out
            .iter()
            .find(|g| g.backing.as_ref().unwrap().len() == 1)
            .expect("second same-source version stays its own card");
        assert_eq!(solo.source_id, "jf-1");
    }

    #[test]
    fn dedup_merges_by_normalized_title_and_exact_year() {
        let a = item("The Matrix", Some(1999), "plex");
        let b = item("the  matrix!", Some(1999), "jf-1"); // punctuation/case folded
        let c = item("The Matrix", Some(2021), "plex"); // remake: different year
        let out = dedup_across_sources(vec![a, b, c]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].backing.as_ref().unwrap().len(), 2);
        assert_eq!(out[1].backing.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn dedup_prefers_richer_display_and_keeps_watch_state() {
        // Bare local parse first, then the server copy with metadata.
        let mut local = item("Dune", Some(2021), "jf-1");
        local.rating_key = "jf-1:/x/dune.mkv".into();
        let mut server = item("Dune", Some(2021), "plex");
        server.rating_key = "plex:42".into();
        server.summary = Some("desert".into());
        server.poster = Some("p".into());
        server.played = Some(false);
        server.view_offset_ms = Some(1234);

        let out = dedup_across_sources(vec![local, server]);
        assert_eq!(out.len(), 1);
        let g = &out[0];
        // Server copy is the face and the first backing (default play target).
        assert_eq!(g.rating_key, "plex:42");
        assert_eq!(g.summary.as_deref(), Some("desert"));
        assert_eq!(g.view_offset_ms, Some(1234));
        let backing = g.backing.as_ref().unwrap();
        assert_eq!(backing.len(), 2);
        assert_eq!(backing[0].rating_key, "plex:42");
    }

    fn kinds() -> std::collections::HashMap<String, &'static str> {
        [("plex".to_string(), "plex"), ("jf".to_string(), "jellyfin")]
            .into_iter()
            .collect()
    }

    #[test]
    fn ranking_prefers_plex_and_points_play_identity_at_winner() {
        let mut a = item("Dune", Some(2021), "jf");
        a.rating_key = "jf:9".into();
        let mut b = item("Dune", Some(2021), "plex");
        b.rating_key = "plex:42".into();
        let groups = dedup_across_sources(vec![a, b]);
        let ranked = rank_backings(groups, &kinds(), &Default::default());
        let g = &ranked[0];
        // Plex outranks Jellyfin/Emby by default (policy ladder).
        assert_eq!(g.rating_key, "plex:42");
        assert_eq!(g.source_id, "plex");
        assert_eq!(g.backing.as_ref().unwrap()[0].source_id, "plex");
        assert!(g.canonical_id.is_some());
    }

    // rev-3 guard, server-only form: every face is a server that can take
    // watched-state actions itself, so no separate watch key is emitted.
    #[test]
    fn merged_watch_key_absent_when_face_is_a_server() {
        let mut a = item("Dune", Some(2021), "plex");
        a.rating_key = "plex:42".into();
        let mut b = item("Dune", Some(2021), "jf");
        b.rating_key = "jf:9".into();
        let groups = dedup_across_sources(vec![a, b]);
        let ranked = rank_backings(groups, &kinds(), &Default::default());
        assert_eq!(ranked[0].watch_key, None);

        let mut only = item("Solo", Some(2020), "plex");
        only.rating_key = "plex:7".into();
        let ranked = rank_backings(
            dedup_across_sources(vec![only]),
            &kinds(),
            &Default::default(),
        );
        assert_eq!(ranked[0].watch_key, None);
    }

    // rev-5 guard: merged watch state is the most-progressed across
    // backings — real progress must survive an earlier plain-unwatched
    // report, and finished beats in-progress.
    #[test]
    fn dedup_adopts_the_most_progressed_watch_state() {
        let mut a = item("Dune", Some(2021), "plex");
        a.played = Some(false); // plain unwatched, reported first
        let mut b = item("Dune", Some(2021), "jf");
        b.played = Some(false);
        b.view_offset_ms = Some(30 * 60 * 1000); // real progress
        let out = dedup_across_sources(vec![a, b]);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].view_offset_ms,
            Some(30 * 60 * 1000),
            "progress must not be hidden by an earlier unwatched report"
        );

        let mut c = item("Alien", Some(1979), "jf");
        c.played = Some(false);
        c.view_offset_ms = Some(1000); // barely started, reported first
        let mut d = item("Alien", Some(1979), "plex");
        d.played = Some(true); // finished elsewhere
        let out = dedup_across_sources(vec![c, d]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].played, Some(true), "finished beats in-progress");
    }

    #[test]
    fn per_title_override_beats_the_default_ranking() {
        let mut a = item("Dune", Some(2021), "plex");
        a.rating_key = "plex:42".into();
        let mut b = item("Dune", Some(2021), "jf");
        b.rating_key = "jf:9".into();
        let groups = dedup_across_sources(vec![a, b]);
        let canonical = canonical_id_of(&groups[0]);
        let overrides = [(canonical, "jf".to_string())].into_iter().collect();
        let ranked = rank_backings(groups, &kinds(), &overrides);
        assert_eq!(ranked[0].rating_key, "jf:9");
        assert_eq!(ranked[0].source_id, "jf");
    }

    // idv-2/idv-6 guard: the detail surface routes to the metadata-richest
    // backing via its own rank, independent of the play override — the
    // play-ordered backing list must not be scanned for it (an override
    // puts the overridden source first).
    #[test]
    fn detail_key_stays_on_the_richest_backing_despite_play_override() {
        let mut a = item("Dune", Some(2021), "plex");
        a.rating_key = "plex:42".into();
        let mut b = item("Dune", Some(2021), "jf");
        b.rating_key = "jf:9".into();
        let groups = dedup_across_sources(vec![a, b]);
        let canonical = canonical_id_of(&groups[0]);
        let overrides = [(canonical, "jf".to_string())].into_iter().collect();
        let ranked = rank_backings(groups, &kinds(), &overrides);
        let g = &ranked[0];
        // The override moves playback to Jellyfin; detail stays on Plex.
        assert_eq!(g.rating_key, "jf:9");
        assert_eq!(g.detail_key.as_deref(), Some("plex:42"));
    }

    // detail_key folds into the play identity when they agree, and never
    // appears on an unmerged entry (no backing list) — callers fall back to
    // rating_key in both cases.
    #[test]
    fn detail_key_absent_when_redundant_or_unmerged() {
        // Default ranking: the play face IS the richest backing.
        let mut a = item("Dune", Some(2021), "plex");
        a.rating_key = "plex:42".into();
        let mut b = item("Dune", Some(2021), "jf");
        b.rating_key = "jf:9".into();
        let ranked = rank_backings(
            dedup_across_sources(vec![a, b]),
            &kinds(),
            &Default::default(),
        );
        assert_eq!(ranked[0].rating_key, "plex:42");
        assert_eq!(ranked[0].detail_key, None);

        // No backing list at all (non-merged path).
        let bare = item("Bare", Some(2019), "plex");
        let ranked = rank_backings(vec![bare], &kinds(), &Default::default());
        assert_eq!(ranked[0].detail_key, None);
    }

    fn episode(source: &str, key: &str, season: Option<u32>, index: Option<u32>) -> ItemDto {
        let mut episode = item("Episode", None, source);
        episode.rating_key = format!("{source}:{key}");
        episode.media_type = Some("episode".to_string());
        episode.parent_index = season;
        episode.index = index;
        episode.parent_rating_key = Some(format!("{source}:season"));
        episode.grandparent_rating_key = Some(format!("{source}:show"));
        episode
    }

    #[tokio::test]
    async fn hierarchy_single_copy_pages_keep_source_errors_and_identity() {
        let state = AppState::for_tests();
        let rows = vec![
            episode("fake", "a", Some(1), Some(2)),
            episode("fake", "b", Some(1), Some(1)),
            episode("fake", "c", Some(1), Some(3)),
        ];
        {
            let mut registry = state.registry.lock().await;
            registry.upsert(std::sync::Arc::new(FakeItems { items: rows }));
            registry.upsert(std::sync::Arc::new(FailingSource));
        }
        let fetch = |source: &str| {
            let copy = crate::source::backing_ref_of(&item("season", None, source));
            let state = &state;
            async move {
                children_page(
                    state,
                    "old-face:season",
                    vec![copy],
                    Some("parent".into()),
                    Some("season"),
                    1,
                    1,
                )
                .await
            }
        };
        assert_eq!(fetch("down").await.unwrap_err(), "server offline");
        let page = fetch("fake").await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].rating_key, "fake:b");
        assert_eq!(
            override_keys(&page[0]),
            [config::child_override_key("episode", "fake:b")]
        );
        assert!(page[0].canonical_id.is_some());

        let plain = children_page(&state, "fake:season", vec![], None, Some("season"), 1, 1)
            .await
            .unwrap();
        assert_eq!(plain[0].rating_key, "fake:b");
        assert!(plain[0].backing.is_none());
        assert!(plain[0].canonical_id.is_none());
    }

    #[test]
    fn hierarchy_saved_choice_follows_surviving_copies_and_reconciles_conflicts() {
        let a = episode("plex", "42", Some(1), Some(1));
        let b = episode("jf", "7", Some(1), Some(1));
        let group = |items| dedup_hierarchy_children(items, "season", "season").remove(0);
        let both = group(vec![a.clone(), b]);
        let one = group(vec![a]);
        let other = group(vec![episode("plex", "43", Some(1), Some(1))]);
        let mut preferences = HashMap::from([("title:episode|".to_owned(), "old".into())]);
        assert_eq!(saved_source(&both, &preferences), Ok(None));
        update_saved_source(&mut preferences, override_keys(&both), Some("jf"));
        assert_eq!(saved_source(&one, &preferences), Ok(Some("jf")));
        assert_eq!(saved_source(&other, &preferences), Ok(None));
        let ranked = rank_backings(vec![both.clone()], &kinds(), &preferences);
        assert_eq!(ranked[0].canonical_id, both.canonical_id);
        assert_eq!(ranked[0].rating_key, "jf:7");
        assert_eq!(ranked[0].parent_rating_key.as_deref(), Some("jf:season"));

        update_saved_source(&mut preferences, override_keys(&one), Some("plex"));
        assert!(saved_source(&both, &preferences).is_err());
        update_saved_source(&mut preferences, override_keys(&both), Some("plex"));
        assert_eq!(saved_source(&both, &preferences), Ok(Some("plex")));
        update_saved_source(&mut preferences, override_keys(&both), None);
        assert_eq!(saved_source(&both, &preferences), Ok(None));
        assert_eq!(preferences.len(), 1);
    }

    #[test]
    fn hierarchy_merges_episode_coordinates_only_inside_the_parent_show() {
        let first = dedup_hierarchy_children(
            vec![
                episode("plex", "ep", Some(2), Some(7)),
                episode("jf", "ep", Some(2), Some(7)),
            ],
            "show:one",
            "season",
        );
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].backing.as_ref().map(Vec::len), Some(2));
        assert_eq!(
            first[0].canonical_id.as_deref(),
            Some("show:one|season:2|episode:7")
        );

        let other_show = dedup_hierarchy_children(
            vec![episode("plex", "ep", Some(2), Some(7))],
            "show:two",
            "season",
        );
        assert_eq!(
            other_show[0].canonical_id.as_deref(),
            Some("show:two|season:2|episode:7")
        );
    }

    #[test]
    fn hierarchy_keeps_ambiguous_or_conflicting_episode_identities_separate() {
        let ambiguous = dedup_hierarchy_children(
            vec![
                episode("plex", "unknown", None, Some(7)),
                episode("jf", "unknown", None, Some(7)),
            ],
            "show:one",
            "season",
        );
        assert_eq!(ambiguous.len(), 2);

        let mut plex = episode("plex", "ep", Some(2), Some(7));
        plex.provider_ids = vec!["tmdb:100".to_string()];
        let mut jellyfin = episode("jf", "ep", Some(2), Some(7));
        jellyfin.provider_ids = vec!["tmdb:200".to_string()];
        let conflicting =
            dedup_hierarchy_children(vec![plex, jellyfin], "show:one", "season");
        assert_eq!(conflicting.len(), 2);
    }

    #[test]
    fn hierarchy_never_collapses_two_items_from_one_source() {
        let groups = dedup_hierarchy_children(
            vec![
                episode("plex", "cut-a", Some(1), Some(1)),
                episode("plex", "cut-b", Some(1), Some(1)),
                episode("jf", "cut", Some(1), Some(1)),
            ],
            "show:one",
            "season",
        );
        // Neither cut is a stronger match for the third copy.
        assert_eq!(groups.len(), 3);
        assert!(groups.iter().all(|group| {
            let backings = group.backing.as_ref().unwrap();
            let mut sources = backings
                .iter()
                .map(|backing| backing.source_id.as_str())
                .collect::<Vec<_>>();
            sources.sort_unstable();
            sources.dedup();
            sources.len() == backings.len()
        }));
    }

    #[test]
    fn hierarchy_number_fallback_respects_conflicts_and_routing() {
        let mut a = episode("plex", "one", Some(2), Some(1));
        let mut b = episode("jf", "two", Some(2), Some(1));
        let mut c = episode("emby", "three", Some(2), Some(1));
        a.provider_ids = vec!["tvdb:1".into()];
        b.provider_ids = vec!["tmdb:2".into()];
        b.summary = Some("Rich".into());
        c.provider_ids = vec!["tvdb:3".into()];
        for rows in [vec![a.clone(), b.clone(), c.clone()], vec![c, b.clone(), a.clone()]] {
            assert_eq!(dedup_hierarchy_children(rows, "parent", "season").len(), 3);
        }
        let merged = dedup_hierarchy_children(vec![a.clone(), b.clone()], "parent", "season");
        assert_eq!(merged.len(), 1);
        let ranked = rank_backings(merged, &kinds(), &Default::default());
        assert_eq!(ranked[0].rating_key, "plex:one");
        assert_eq!(ranked[0].parent_rating_key.as_deref(), Some("plex:season"));
        assert_eq!(ranked[0].grandparent_rating_key.as_deref(), Some("plex:show"));

        a.provider_ids.clear();
        for row in [&mut a, &mut b] {
            row.media_type = Some("season".into());
            row.index = Some(0);
            row.parent_index = None;
        }
        let groups = dedup_hierarchy_children(vec![a, b], "show", "show");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].backing.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn hierarchy_direct_episodes_match_by_typed_provider_only() {
        let mut a = episode("plex", "a", Some(2), Some(0));
        a.provider_ids = vec!["tvdb:1".into()];
        let mut b = episode("jf", "b", Some(2), Some(0));
        b.provider_ids = a.provider_ids.clone();
        let mut season = episode("emby", "s", None, Some(2));
        season.media_type = Some("season".into());
        season.provider_ids = a.provider_ids.clone();
        let group = |rows| dedup_hierarchy_children(rows, "parent", "show");

        let merged = group(vec![a.clone(), b.clone(), season]);
        assert_eq!(merged.len(), 2);
        let ep = merged.iter().find(|g| episode_item(g)).unwrap();
        assert_eq!(ep.backing.as_ref().unwrap().len(), 2);

        let mut cut = a.clone();
        cut.rating_key = "plex:cut".into();
        assert_eq!(group(vec![a.clone(), b.clone(), cut]).len(), 3);
        a.provider_ids.push("tmdb:1".into());
        b.provider_ids.push("tmdb:2".into());
        assert_eq!(group(vec![a.clone(), b.clone()]).len(), 2);
        b.provider_ids.clear();
        assert_eq!(group(vec![a, b]).len(), 2);
    }

    #[test]
    fn hierarchy_merges_provider_groups_without_losing_copies() {
        let mut a = episode("plex", "a", Some(1), Some(1));
        let mut b = episode("jf", "b", Some(1), Some(1));
        let mut c = episode("emby", "c", Some(1), Some(1));
        let d = episode("plex2", "d", Some(1), Some(1));
        a.provider_ids = vec!["tvdb:1".into()];
        b.provider_ids = vec!["tvdb:1".into(), "tmdb:3".into()];
        c.provider_ids = vec!["tmdb:3".into()];
        let rows = vec![a, b, c, d];
        let forward = dedup_hierarchy_children(rows.clone(), "p", "season");
        let backward = dedup_hierarchy_children(rows.into_iter().rev().collect(), "p", "season");
        assert_eq!(forward.len(), 1);
        assert_eq!(forward[0].backing.as_ref().unwrap().len(), 4);
        assert_eq!(forward[0].backing, backward[0].backing);
    }

    #[test]
    fn hierarchy_backings_retain_each_sources_parent_path() {
        let groups = dedup_hierarchy_children(
            vec![
                episode("plex", "ep", Some(1), Some(2)),
                episode("jf", "ep", Some(1), Some(2)),
            ],
            "show:one",
            "season",
        );
        let backings = groups[0].backing.as_ref().unwrap();
        assert!(backings.iter().any(|backing| {
            backing.source_id == "plex"
                && backing.parent_rating_key.as_deref() == Some("plex:season")
                && backing.grandparent_rating_key.as_deref() == Some("plex:show")
        }));
        assert!(backings.iter().any(|backing| {
            backing.source_id == "jf"
                && backing.parent_rating_key.as_deref() == Some("jf:season")
                && backing.grandparent_rating_key.as_deref() == Some("jf:show")
        }));
    }

    #[test]
    fn continuation_recovers_every_show_and_season_parent_copy() {
        let mut current = dedup_hierarchy_children(
            vec![
                episode("plex", "ep", Some(1), Some(2)),
                episode("jf", "ep", Some(1), Some(2)),
            ],
            "show:one",
            "season",
        )
        .remove(0);
        current.source_id = "jf".to_string();
        current.rating_key = "jf:ep".to_string();

        let shows = hierarchy_parent_backings(&current, true);
        let seasons = hierarchy_parent_backings(&current, false);
        assert_eq!(
            shows
                .iter()
                .map(|backing| backing.rating_key.as_str())
                .collect::<Vec<_>>(),
            ["jf:show", "plex:show"]
        );
        assert_eq!(
            seasons
                .iter()
                .map(|backing| backing.rating_key.as_str())
                .collect::<Vec<_>>(),
            ["jf:season", "plex:season"]
        );
    }
}

#[tauri::command]
pub async fn search(
    query: String,
    source_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<ItemDto>, String> {
    let q = query.trim().to_string();
    if q.len() < 2 {
        return Ok(vec![]);
    }
    if q.len() > MAX_SEARCH_LEN {
        return Err("search query is too long".into());
    }
    let sources = state
        .registry
        .lock()
        .await
        .selected(source_id.as_deref())?;
    // Search: an empty result is a legitimate "no matches", so don't turn it into
    // an error just because one backend hiccuped (error only if all failed).
    aggregate(sources, false, move |s| {
        let q = q.clone();
        async move { s.search(&q).await }
    })
    .await
}

fn merged_children_fingerprint(
    canonical_id: Option<&str>,
    media_type: Option<&str>,
    backings: &[BackingRef],
) -> String {
    let mut identities = backings
        .iter()
        .map(|backing| format!("{}:{}", backing.source_id, backing.rating_key))
        .collect::<Vec<_>>();
    identities.sort();
    format!(
        "{}|{}|{}",
        canonical_id.unwrap_or(""),
        media_type.unwrap_or(""),
        identities.join("|")
    )
}

fn hierarchy_coordinate(item: &ItemDto, parent_media_type: &str) -> Option<(u32, u32)> {
    match parent_media_type {
        "show" if item.media_type.as_deref() == Some("season") => Some((item.index?, 0)),
        "season" if item.media_type.as_deref() == Some("episode") => {
            Some((item.parent_index?, item.index?))
        }
        _ => None,
    }
}

/// A shared number never resolves competing versions or contradictory
/// provider evidence. Check the whole bucket, including every prior merge.
fn compatible_children(items: &[ItemDto]) -> bool {
    let mut sources = std::collections::HashSet::new();
    let mut ids = HashMap::new();
    for item in items {
        if let Some(backings) = &item.backing {
            for copy in backings {
                if !sources.insert(&copy.source_id) {
                    return false;
                }
            }
        }
        for (provider, id) in item.provider_ids.iter().filter_map(|id| id.split_once(':')) {
            if ids.insert(provider, id).is_some_and(|prior| prior != id) {
                return false;
            }
        }
    }
    true
}

fn hierarchy_canonical_id(
    item: &ItemDto,
    parent_canonical_id: &str,
    parent_media_type: &str,
) -> String {
    if let Some(provider_id) = item.provider_ids.iter().min() {
        return provider_id.clone();
    }
    match hierarchy_coordinate(item, parent_media_type) {
        Some((season, 0)) if parent_media_type == "show" => {
            format!("{parent_canonical_id}|season:{season}")
        }
        Some((season, episode)) => {
            format!("{parent_canonical_id}|season:{season}|episode:{episode}")
        }
        None => format!(
            "{parent_canonical_id}|copy:{}:{}",
            item.source_id, item.rating_key
        ),
    }
}

fn merge_hierarchy_item(group: &mut ItemDto, item: ItemDto) {
    let backing = group.backing.get_or_insert_with(Vec::new);
    // Both sides can already represent several provider-matched copies.
    if let Some(copies) = &item.backing {
        backing.extend(copies.iter().cloned());
    }

    if watch_rank(item.played, item.view_offset_ms)
        > watch_rank(group.played, group.view_offset_ms)
    {
        group.played = item.played;
        group.view_offset_ms = item.view_offset_ms;
    }
    group.added_at_ms = group.added_at_ms.max(item.added_at_ms);
    group.last_watched_at_ms = group.last_watched_at_ms.max(item.last_watched_at_ms);

    let richness = |candidate: &ItemDto| {
        candidate.summary.is_some() as u8
            + candidate.poster.is_some() as u8
            + candidate.year.is_some() as u8
    };
    if richness(&item) > richness(group) {
        let keep_backing = group.backing.take();
        let keep_played = group.played;
        let keep_offset = group.view_offset_ms;
        let keep_added = group.added_at_ms;
        let keep_last_watched = group.last_watched_at_ms;
        let mut provider_ids = std::mem::take(&mut group.provider_ids);
        for provider_id in &item.provider_ids {
            if !provider_ids.contains(provider_id) {
                provider_ids.push(provider_id.clone());
            }
        }
        *group = item;
        group.provider_ids = provider_ids;
        group.backing = keep_backing;
        if watch_rank(keep_played, keep_offset)
            > watch_rank(group.played, group.view_offset_ms)
        {
            group.played = keep_played;
            group.view_offset_ms = keep_offset;
        }
        group.added_at_ms = keep_added;
        group.last_watched_at_ms = keep_last_watched;
    } else {
        for provider_id in item.provider_ids {
            if !group.provider_ids.contains(&provider_id) {
                group.provider_ids.push(provider_id);
            }
        }
    }
}

fn collapse_children(mut candidates: Vec<ItemDto>) -> Vec<ItemDto> {
    if candidates.len() < 2 || !compatible_children(&candidates) {
        return candidates;
    }
    let mut group = candidates.remove(0);
    for item in candidates {
        merge_hierarchy_item(&mut group, item);
    }
    vec![group]
}

fn dedup_hierarchy_children(
    mut items: Vec<ItemDto>,
    parent_canonical_id: &str,
    parent_media_type: &str,
) -> Vec<ItemDto> {
    // JoinSet completion order must not decide a tied face or a match.
    items.sort_by(|a, b| (&a.source_id, &a.rating_key).cmp(&(&b.source_id, &b.rating_key)));
    // A show can return seasons and direct episodes. Their IDs can
    // overlap, and only seasons have a usable coordinate under a show.
    let typed_id = |item: &ItemDto, id: &str| (item.media_type.clone(), id.to_owned());
    let mut by_id = HashMap::<_, Vec<usize>>::new();
    let mut groups = Vec::new();
    let mut pending = Vec::new();
    for mut item in items {
        item.backing = Some(vec![crate::source::backing_ref_of(&item)]);
        if !matches!(
            (parent_media_type, item.media_type.as_deref()),
            ("show", Some("season" | "episode")) | ("season", Some("episode"))
        ) {
            groups.push(item);
            continue;
        }
        for id in &item.provider_ids {
            by_id
                .entry(typed_id(&item, id))
                .or_default()
                .push(pending.len());
        }
        pending.push(Some(item));
    }

    // First gather connected provider identities. Only then consider
    // coordinates, so a row without IDs cannot bridge incompatible groups.
    let mut by_number = std::collections::BTreeMap::<_, Vec<ItemDto>>::new();
    for root in 0..pending.len() {
        let mut stack = vec![root];
        let mut component = Vec::new();
        while let Some(index) = stack.pop() {
            let Some(item) = pending[index].take() else {
                continue;
            };
            for id in &item.provider_ids {
                if let Some(others) = by_id.remove(&typed_id(&item, id)) {
                    stack.extend(others);
                }
            }
            component.push(item);
        }
        component.sort_by(|a, b| a.source_id.cmp(&b.source_id));
        for item in collapse_children(component) {
            if let Some(number) = hierarchy_coordinate(&item, parent_media_type) {
                by_number.entry(number).or_default().push(item);
            } else {
                groups.push(item);
            }
        }
    }
    for candidates in by_number.into_values() {
        groups.extend(collapse_children(candidates));
    }
    for group in &mut groups {
        group.canonical_id = Some(hierarchy_canonical_id(
            group,
            parent_canonical_id,
            parent_media_type,
        ));
    }
    groups
}

fn sort_hierarchy_children(items: &mut [ItemDto]) {
    items.sort_by(|left, right| {
        left.parent_index
            .unwrap_or(u32::MAX)
            .cmp(&right.parent_index.unwrap_or(u32::MAX))
            .then_with(|| {
                left.index
                    .unwrap_or(u32::MAX)
                    .cmp(&right.index.unwrap_or(u32::MAX))
            })
            .then_with(|| left.title.to_lowercase().cmp(&right.title.to_lowercase()))
            .then_with(|| left.canonical_id.cmp(&right.canonical_id))
            .then_with(|| left.source_id.cmp(&right.source_id))
            .then_with(|| left.rating_key.cmp(&right.rating_key))
    });
}

async fn fetch_merged_children(
    state: &AppState,
    backings: &[BackingRef],
    parent_canonical_id: &str,
    parent_media_type: &str,
) -> Result<Vec<ItemDto>, String> {
    crate::durable::ensure_commands_ready()?;
    let (routes, kinds) = {
        let registry = state.registry.lock().await;
        let kinds = registry
            .all()
            .iter()
            .map(|source| (source.id(), source.kind()))
            .collect::<HashMap<_, _>>();
        let routes = backings
            .iter()
            .filter_map(|backing| registry.route(&backing.rating_key).ok())
            .collect::<Vec<_>>();
        (routes, kinds)
    };
    if routes.is_empty() {
        return Err("none of this title's source copies is still configured".to_string());
    }

    let mut jobs = tokio::task::JoinSet::new();
    for (source, raw) in routes {
        jobs.spawn(async move {
            tokio::time::timeout(Duration::from_secs(20), all_children(&source, &raw)).await
        });
    }
    let mut children = Vec::new();
    let mut succeeded = false;
    while let Some(result) = jobs.join_next().await {
        if let Ok(Ok(Ok(mut items))) = result {
            succeeded = true;
            children.append(&mut items);
        }
    }
    if !succeeded {
        return Err("none of this title's source copies is reachable".to_string());
    }

    let overrides = config::load_config()
        .map_err(|_| "could not read Vela settings".to_string())?
        .merged_overrides;
    let mut merged = rank_backings(
        dedup_hierarchy_children(children, parent_canonical_id, parent_media_type),
        &kinds,
        &overrides,
    );
    sort_hierarchy_children(&mut merged);
    Ok(merged)
}

/// Children of a show (seasons) or season (episodes), for drill-down navigation.
#[tauri::command]
pub async fn get_children(
    rating_key: String,
    backing: Option<Vec<BackingRef>>,
    canonical_id: Option<String>,
    media_type: Option<String>,
    start: usize,
    size: usize,
    state: State<'_, AppState>,
) -> Result<Vec<ItemDto>, String> {
    children_page(
        &state,
        &rating_key,
        backing.unwrap_or_default(),
        canonical_id,
        media_type.as_deref(),
        start,
        size,
    )
    .await
}

async fn children_page(
    state: &AppState,
    rating_key: &str,
    mut backings: Vec<BackingRef>,
    canonical_id: Option<String>,
    media_type: Option<&str>,
    start: usize,
    size: usize,
) -> Result<Vec<ItemDto>, String> {
    let size = clamp_page_size(size);
    backings.sort_by(|left, right| {
        left.source_id
            .cmp(&right.source_id)
            .then_with(|| left.rating_key.cmp(&right.rating_key))
    });
    backings.dedup_by(|left, right| {
        left.source_id == right.source_id && left.rating_key == right.rating_key
    });
    if backings.len() > 1 {
        let parent_media_type = media_type.unwrap_or("");
        if !matches!(parent_media_type, "show" | "season") {
            return Err("merged children require a show or season parent".to_string());
        }
        let fingerprint =
            merged_children_fingerprint(canonical_id.as_deref(), media_type, &backings);
        if start > 0 {
            let snapshot = state.merged_children_snapshot.lock().await;
            if let Some(snapshot) = snapshot
                .as_ref()
                .filter(|snapshot| snapshot.fingerprint == fingerprint)
            {
                return Ok(snapshot
                    .items
                    .iter()
                    .skip(start)
                    .take(size)
                    .cloned()
                    .collect());
            }
        }
        let parent_canonical_id = canonical_id.unwrap_or_else(|| {
            format!(
                "hierarchy:{}",
                backings
                    .iter()
                    .map(|backing| format!("{}:{}", backing.source_id, backing.rating_key))
                    .collect::<Vec<_>>()
                    .join("|")
            )
        });
        let items = fetch_merged_children(
            state,
            &backings,
            &parent_canonical_id,
            parent_media_type,
        )
        .await?;
        let page = items.iter().skip(start).take(size).cloned().collect();
        *state.merged_children_snapshot.lock().await = Some(MergedChildrenSnapshot {
            fingerprint,
            items,
        });
        return Ok(page);
    }
    // One copy needs no fan-out, all-pages deadline or reordering. Route
    // by the surviving parent and preserve the server's own errors.
    let single = match (backings.as_slice(), canonical_id.as_deref(), media_type) {
        ([copy], Some(parent), Some(kind @ ("show" | "season"))) => {
            Some((copy.rating_key.as_str(), parent, kind))
        }
        _ => None,
    };
    let key = single.map_or(rating_key, |(key, _, _)| key);
    let (src, raw) = state.registry.lock().await.route(key)?;
    let mut page = src.children(&raw, start, size).await?;
    if let Some((_, parent, kind)) = single {
        for row in &mut page {
            row.backing = Some(vec![crate::source::backing_ref_of(row)]);
            row.canonical_id = Some(hierarchy_canonical_id(row, parent, kind));
        }
    }
    Ok(page)
}

/// Full metadata for one item — the detail / "more info" surface. Routes by the
/// namespaced key; the registry lock is released before the (network) call.
/// Sources that can't enrich the item return an error the caller degrades on.
#[tauri::command]
pub async fn get_item_detail(
    rating_key: String,
    state: State<'_, AppState>,
) -> Result<DetailDto, String> {
    let (src, raw) = state.registry.lock().await.route(&rating_key)?;
    src.item_detail(&raw).await
}

/// Everything in a source's libraries featuring a person — the clickable
/// actor/director/writer browse. Routes by the namespaced person key; the
/// registry lock is released before the (network) call. Unsupported sources
/// return an error the caller degrades on.
#[tauri::command]
pub async fn get_person_items(
    person_key: String,
    kind: String,
    state: State<'_, AppState>,
) -> Result<Vec<ItemDto>, String> {
    let (src, raw) = state.registry.lock().await.route(&person_key)?;
    src.person_items(&raw, &kind).await
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WatchStateMutationDto {
    pub succeeded_sources: usize,
    pub failed_sources: usize,
    pub failed_source_names: Vec<String>,
}

struct WatchMutationTarget {
    source: std::sync::Arc<dyn MediaSource>,
    source_name: String,
    raw_key: String,
}

struct PreparedWatchMutations {
    targets: Vec<WatchMutationTarget>,
    failed_sources: usize,
    failed_source_names: Vec<String>,
}

/// Resolve every still-configured title backing while holding the registry
/// lock, then release it before any provider call. Backings for sources the
/// user removed are no longer mutation targets; malformed identities for a
/// source that still exists count as a safe, named failure.
async fn prepare_watch_mutations(
    source_registry: &tokio::sync::Mutex<crate::source::SourceRegistry>,
    backings: &[BackingRef],
) -> PreparedWatchMutations {
    let registry = source_registry.lock().await;
    let mut targets = Vec::new();
    let mut failed_source_names = Vec::new();
    for backing in backings {
        let Some(configured_source) = registry.get(&backing.source_id) else {
            continue;
        };
        let correctly_namespaced = backing
            .rating_key
            .split_once(':')
            .is_some_and(|(source_id, _)| source_id == backing.source_id);
        if !correctly_namespaced {
            failed_source_names.push(configured_source.name());
            continue;
        }
        match registry.route(&backing.rating_key) {
            Ok((source, raw_key)) => targets.push(WatchMutationTarget {
                source_name: source.name(),
                source,
                raw_key,
            }),
            Err(_) => failed_source_names.push(configured_source.name()),
        }
    }
    let failed_sources = failed_source_names.len();
    PreparedWatchMutations {
        targets,
        failed_sources,
        failed_source_names,
    }
}

/// Run each provider mutation independently. Provider error text is discarded:
/// it may contain request details or credentials and never belongs in an IPC
/// result. Source display names and aggregate counts are the entire public
/// failure surface.
async fn execute_watch_mutations(
    prepared: PreparedWatchMutations,
    played: bool,
) -> WatchStateMutationDto {
    let mut jobs = tokio::task::JoinSet::new();
    for target in prepared.targets {
        jobs.spawn(async move {
            let result = target.source.mark_played(&target.raw_key, played).await;
            (target.source_name, result.is_ok())
        });
    }

    let mut succeeded_sources = 0;
    let mut failed_sources = prepared.failed_sources;
    let mut failed_source_names = prepared.failed_source_names;
    while let Some(joined) = jobs.join_next().await {
        match joined {
            Ok((_source_name, true)) => succeeded_sources += 1,
            Ok((source_name, false)) => {
                failed_sources += 1;
                failed_source_names.push(source_name);
            }
            Err(_) => {
                failed_sources += 1;
                failed_source_names.push("Unavailable source".to_string());
            }
        }
    }
    failed_source_names.sort();
    failed_source_names.dedup();
    WatchStateMutationDto {
        succeeded_sources,
        failed_sources,
        failed_source_names,
    }
}

fn all_watch_mutations_failed(result: &WatchStateMutationDto) -> bool {
    result.succeeded_sources == 0
}

fn total_watch_failure_message(result: &WatchStateMutationDto) -> String {
    if result.failed_source_names.is_empty() {
        return "none of this title's sources is currently configured".to_string();
    }
    format!(
        "watched-state update failed on all {} configured source(s): {}",
        result.failed_sources,
        result.failed_source_names.join(", ")
    )
}

/// Mark an item watched/unwatched on every currently configured backing. All
/// routes are captured before the independent provider calls begin.
#[tauri::command]
pub async fn set_watched(
    item: ItemDto,
    played: bool,
    state: State<'_, AppState>,
) -> Result<WatchStateMutationDto, String> {
    // One edit at a time: overlapping curate-first hides and failure
    // rollbacks must not interleave (undo tokens carry no generation).
    let _edit = state.watch_edit_lock.lock().await;
    let backings = watched_state_backings(&item);
    let prepared = prepare_watch_mutations(&state.registry, &backings).await;
    // Watched-state edits curate Continue Watching in the same op (owner
    // decision 2026-07-10): watched OR reset-to-unwatched, the item is no
    // longer "recently played and not finished". Drop the recents entry AND
    // tombstone its identity set — the frozen local snapshot would otherwise
    // keep masking the new server state in the hero merge, and a lagging
    // server hub copy would resurface it. Playing the item again clears the
    // tombstone; the explicit remove action stays the keep-progress dismiss.
    //
    // Curate BEFORE the server call: `mark_played` can take up to ~15s
    // (client timeouts, Plex rediscover+retry), and a play recorded inside
    // that window would be dropped by a delayed curation — losing a
    // sub-threshold resume position that only Vela's stamp holds (plan
    // review r4). On a failed server edit, the undo token restores the
    // exact pre-curation state; newer play activity, if any landed
    // meanwhile, wins over the restore.
    let key = item
        .watch_key
        .clone()
        .unwrap_or_else(|| item.rating_key.clone());
    let undo = config::update(move |cfg| Ok(crate::recents::hide_with_undo(cfg, &key)))?;
    let result = execute_watch_mutations(prepared, played).await;
    if all_watch_mutations_failed(&result) {
        let error = total_watch_failure_message(&result);
        let _ = config::update(move |cfg| {
            crate::recents::restore_hidden(cfg, undo);
            Ok(())
        });
        return Err(error);
    }
    Ok(result)
}

// ---- playback ------------------------------------------------------------

const MAX_PLAYBACK_SIGNALS: usize = 64;
const MAX_PLAYBACK_CHOICES: usize = 16;
const PLAYBACK_CHOICE_TTL: Duration = Duration::from_secs(120);

#[derive(Default)]
struct PlaybackSignals {
    eof: VecDeque<String>,
    ended: VecDeque<PlaybackCompletion>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlaybackCompletion {
    pub session_id: String,
    pub item_key: String,
    /// The tracker (or a queue eviction) already sent the first end report.
    /// The dispatcher sends it after admission only while it is still owed.
    #[serde(skip)]
    pub first_report_sent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watch_key: Option<String>,
    /// Internal ordering evidence for exact-session curation. The continuation
    /// payload remains ids only.
    #[serde(skip)]
    pub started_at_ms: u64,
    /// Immutable title identities captured when this exact playback launched.
    /// They stay backend-only so completion events remain ids-only.
    #[serde(skip)]
    pub watch_backings: Vec<BackingRef>,
    pub media_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSourceChoiceDto {
    pub source_id: String,
    pub source_name: String,
    pub locality: String,
    pub quality_label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSourceChoiceRequestDto {
    pub request_id: String,
    pub title: String,
    pub choices: Vec<PlaybackSourceChoiceDto>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PlayCommandResult {
    Started { session_id: String },
    Superseded,
    SourceChoiceRequired {
        request: PlaybackSourceChoiceRequestDto,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaybackRunKind {
    Series,
    VelaPlaylist,
    ServerPlaylist,
}

#[derive(Debug, Clone)]
pub(crate) struct PlaybackRunState {
    session_id: String,
    kind: PlaybackRunKind,
    affinity_source_id: Option<String>,
}

#[derive(Debug, Clone)]
struct PendingPlaybackChoice {
    request: PlaybackSourceChoiceRequestDto,
    created_at: Instant,
    item: ItemDto,
    start_from_beginning: bool,
    session_id: String,
    playlist: Option<PlaylistLocation>,
    replace_session: Option<String>,
    /// The run awaits this choice: a successor's, or a manual choice the
    /// completion dispatcher has met instead of starting a successor.
    run_waiting: bool,
    run_kind: Option<PlaybackRunKind>,
}

#[derive(Default)]
pub(crate) struct PlaybackChoiceRequests {
    entries: VecDeque<PendingPlaybackChoice>,
}

impl PlaybackChoiceRequests {
    fn prune_at(&mut self, now: Instant) {
        self.entries.retain(|entry| {
            now.checked_duration_since(entry.created_at)
                .is_some_and(|age| age <= PLAYBACK_CHOICE_TTL)
        });
    }

    fn insert_at(&mut self, pending: PendingPlaybackChoice, now: Instant) {
        self.prune_at(now);
        self.entries
            .retain(|entry| entry.request.request_id != pending.request.request_id);
        self.entries.push_back(pending);
        while self.entries.len() > MAX_PLAYBACK_CHOICES {
            self.entries.pop_front();
        }
    }

    fn request_at(
        &mut self,
        request_id: &str,
        now: Instant,
    ) -> Option<PlaybackSourceChoiceRequestDto> {
        self.prune_at(now);
        self.entries
            .iter()
            .find(|entry| entry.request.request_id == request_id)
            .map(|entry| entry.request.clone())
    }

    fn take_at(&mut self, request_id: &str, now: Instant) -> Option<PendingPlaybackChoice> {
        self.prune_at(now);
        let index = self
            .entries
            .iter()
            .position(|entry| entry.request.request_id == request_id)?;
        self.entries.remove(index)
    }

    fn clear(&mut self) {
        self.entries.clear();
    }

    fn clear_for_session(&mut self, session_id: &str) {
        self.entries.retain(|entry| {
            entry.replace_session.as_deref() != Some(session_id)
                && entry.session_id != session_id
        });
    }

    /// Whether any choice is still waiting for the user.
    fn has_pending(&mut self, now: Instant) -> bool {
        self.prune_at(now);
        !self.entries.is_empty()
    }

    /// Mark every manual choice on whose account the dispatcher says a
    /// successor is being chosen. Taking a choice uses this same lock.
    fn mark_manual_pending(&mut self, now: Instant) -> bool {
        self.prune_at(now);
        let mut found = false;
        for entry in self
            .entries
            .iter_mut()
            .filter(|entry| entry.replace_session.is_none())
        {
            entry.run_waiting = true;
            found = true;
        }
        found
    }
}

/// The observation handle of one play that started, and the player it ran in.
#[derive(Clone)]
pub(crate) struct PlaybackWindowSession {
    session_id: String,
    /// The player that ran the play. Only the external player has a window of
    /// its own: an embedded play's observation says nothing about how an mpv
    /// window should open.
    player: crate::player::PlayerKind,
    observation: playback::WindowStateObservation,
}

/// What this run of Vela knows about its plays' windows. Both parts are
/// written only when a play starts (`publish_started_play`), so they outlive
/// the play's mpv and any failed launch after it.
///
/// They are two because they answer different questions (review finding
/// pw-6). How the next mpv window opens, in this run and in the next one
/// (what a play's end or Vela's exit saves), is the last EXTERNAL play's
/// business, and an embedded play in between must not erase it. What the
/// latest play of either player observed is what the display shown in the
/// settings, and an embedded play's exact successor, go by.
#[derive(Default)]
pub(crate) struct PlaybackWindowRecord {
    /// The latest play that started, in either player.
    latest: Option<PlaybackWindowSession>,
    /// The latest play that started in mpv's own window. Every later play in
    /// this run, manual or automatic, opens its window the way this one left
    /// it; while there is none, the player window setting decides.
    last_external: Option<PlaybackWindowSession>,
}

impl PlaybackWindowRecord {
    /// A play has started: it is the latest, and, when it runs in mpv's own
    /// window, the window the next play opens from.
    fn publish(&mut self, started: PlaybackWindowSession) {
        if started.player == crate::player::PlayerKind::External {
            self.last_external = Some(started.clone());
        }
        self.latest = Some(started);
    }

    fn latest(&self) -> Option<&PlaybackWindowSession> {
        self.latest.as_ref()
    }

    fn last_external(&self) -> Option<&PlaybackWindowSession> {
        self.last_external.as_ref()
    }
}

/// A health sampler's verdict, waiting for something that can act on it.
pub(crate) struct StepDownRequest {
    /// The play that produced the verdict. A relaunch is refused if this is no
    /// longer the active session: by then the verdict describes a player the
    /// user has already replaced.
    pub session_id: String,
    pub position_ms: u64,
    pub reason: crate::automatic::StepDownReason,
    /// Steps already taken in this LOGICAL play. A step-down relaunches mpv, so
    /// without carrying this the cap would reset on every step and Automatic
    /// would walk to the floor two rungs at a time.
    pub steps_taken: u32,
    /// The quality this play is ACTUALLY running at.
    ///
    /// Carried, not reconstructed. It was briefly derived by replaying the step
    /// count one rung at a time, which desynchronised the moment stepping
    /// became bitrate-aware and could skip rungs: a 10 Mbps source stepped to
    /// 8 Mbps, was reconstructed as 20 Mbps, and stepped to 8 Mbps again —
    /// burning its second and last step on the tier it was already playing
    /// (codex review of `a8a9fec..081f601`).
    pub current_quality: String,
}

/// Carries a verdict from the sampler thread to the async dispatcher that can
/// start a new play, the same shape `PlaybackAdvance` uses for clean EOF.
///
/// Holds ONE request, replaced rather than queued: a second verdict can only
/// describe a play the first is already replacing.
#[derive(Default)]
pub(crate) struct StepDownQueue {
    pending: std::sync::Mutex<Option<StepDownRequest>>,
    changed: tokio::sync::Notify,
}

impl StepDownQueue {
    pub(crate) fn request(&self, request: StepDownRequest) {
        *self
            .pending
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(request);
        self.changed.notify_one();
    }

    pub(crate) async fn next(&self) -> StepDownRequest {
        loop {
            // Register interest BEFORE checking, or a request arriving between
            // the check and the wait would not wake this loop.
            let changed = self.changed.notified();
            if let Some(request) = self
                .pending
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take()
            {
                return request;
            }
            changed.await;
        }
    }
}

/// Act on one verdict: relaunch the running play one tier lower, at the
/// position it had reached. Returns the tier it stepped to, for the caller's
/// log and for tests; `None` means the verdict was declined, which is ordinary.
pub(crate) async fn apply_step_down(
    state: &AppState,
    request: StepDownRequest,
) -> Option<crate::source::QualityTier> {
    // The verdict describes one exact player. If the user has since started
    // something else, that player is already gone and stepping it down would
    // replace whatever they chose instead.
    let item = {
        let active = state.active_playback_item.lock().await;
        match active.as_ref() {
            Some((session, item)) if *session == request.session_id => item.clone(),
            _ => return None,
        }
    };

    // What this copy can actually be delivered as, asked only now: a verdict is
    // rare, and paying a decision round trip on every play to prepare for one
    // would tax everybody who never steps down.
    let (source, key) = {
        let registry = state.registry.lock().await;
        registry.route(&item.rating_key).ok()?
    };
    let options = source.playback_options(&key, None).await.ok()?;
    // Below what is actually playing, not merely the next rung: the ladder is
    // resolution-filtered, so its top rung can exceed a modest source's own
    // bitrate and "stepping down" would ask the link for MORE (finding `or-5`).
    // The current quality is CARRIED by the request, never replayed from the
    // step count: replaying advanced one rung per step while the real step can
    // skip several, so the two desynchronised and step two repeated step one.
    let next = crate::source::next_tier_below_bitrate(
        &request.current_quality,
        &options.tiers,
        options.source_bitrate_kbps,
    )?;

    eprintln!(
        "vela: {} — stepping down to {}",
        match request.reason {
            crate::automatic::StepDownReason::DropStorm =>
                "playback is dropping frames faster than it can decode",
            crate::automatic::StepDownReason::StarvingCache =>
                "playback keeps running out of buffered video",
        },
        next.id
    );

    // A step-down replaces the current play IN PLACE, so it must inherit that
    // play's sequence context. Launching without it cleared the cursor and the
    // run state, and the next playlist entry or next episode then never started
    // when this one ended (finding `or-2`, codex openreview 2026-07-26). Both
    // are taken only when they belong to the session being replaced.
    let playlist = {
        let cursor = state.playlist_cursor.lock().await;
        cursor
            .as_ref()
            .filter(|held| held.session_id == request.session_id)
            .map(|held| PlaylistLocation {
                owner: held.owner,
                playlist_id: held.playlist_id.clone(),
                entry_id: held.entry_id.clone(),
                index: held.index,
            })
    };
    let (run_kind, affinity) = {
        let run = state.playback_run.lock().await;
        match run.as_ref().filter(|held| held.session_id == request.session_id) {
            Some(held) => (Some(held.kind), held.affinity_source_id.clone()),
            None => (None, None),
        }
    };
    // Pin the relaunch to the copy already playing. Without this, Ask Every Time
    // re-entered source selection for a duplicate title and returned an
    // unobservable `SourceChoiceRequired` — the running play was never replaced
    // and no further verdict was emitted (finding `or-3`). The item carries the
    // source it resolved to; the run's affinity is the fallback for a sequence
    // that pinned one earlier. Never persisted: Automatic picked this, not the
    // user, so `persist_explicit_choice` stays false below.
    let explicit_source = Some(item.source_id.clone()).filter(|id| !id.is_empty()).or(affinity);

    // The replacement plays in the player it replaces, whatever the setting
    // says by now: switching players in the middle of a title is not what a
    // drop in quality means.
    let replaced_player = state
        .active_playback_player
        .lock()
        .await
        .as_ref()
        .filter(|(session, _)| session == &request.session_id)
        .map(|(_, kind)| *kind);

    let session_id = uuid::Uuid::new_v4().to_string();
    let outcome = play_by_key(
        state,
        PlayLaunchRequest {
            item: &item,
            start_from_beginning: false,
            session_id: &session_id,
            playlist,
            // This replaces the exact play the verdict came from, and nothing
            // else: a race with the user's own choice must lose.
            replace_session: Some(&request.session_id),
            run_kind,
            explicit_source_id: explicit_source.as_deref(),
            persist_explicit_choice: false,
            quality_override: Some(next.id),
            resume_override_ms: Some(request.position_ms),
            osd_notice: Some(short_quality_notice(next)),
            steps_taken: request.steps_taken + 1,
            continues_automatic: true,
            player: replaced_player,
        },
    )
    .await;
    match outcome {
        Ok(_) => Some(next),
        Err(failure) => {
            eprintln!("vela: couldn't lower the quality: {}", failure.message);
            None
        }
    }
}

/// The OSD line for a step-down. Deliberately tiny — mpv's OSD is large, and
/// this is an explanation, not an announcement (owner, 2026-07-25).
fn short_quality_notice(tier: crate::source::QualityTier) -> String {
    if tier.bitrate_kbps >= 1000 && tier.bitrate_kbps.is_multiple_of(1000) {
        format!("↓ {} Mbps", tier.bitrate_kbps / 1000)
    } else if tier.bitrate_kbps >= 1000 {
        format!("↓ {:.1} Mbps", tier.bitrate_kbps as f64 / 1000.0)
    } else {
        format!("↓ {} kbps", tier.bitrate_kbps)
    }
}

/// A server-side transcode Vela started and is therefore obliged to stop.
///
/// It holds the source itself rather than an id to look up later: the play must
/// remain stoppable even if the user disconnects that server while it is still
/// running. Neither backend has a keep-alive and how an abandoned session
/// expires is unknown, so the DELETE is mandatory, not best-effort.
pub(crate) struct ActiveTranscode {
    source: std::sync::Arc<dyn MediaSource>,
    session: String,
}

/// Where that record lives while the play runs. `AppState` owns it so that app
/// exit — which kills mpv and returns without waiting for any tracker tail —
/// still has something to drain (finding `tr-4`).
pub(crate) type ActiveTranscodeSlot = std::sync::Arc<std::sync::Mutex<Option<ActiveTranscode>>>;

/// Bounded so a shutdown can never hang on an unreachable server. Matches the
/// tracker's own HTTP deadline in `playback.rs`.
const TRANSCODE_TEARDOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// Install the record for a play that started a transcode, returning whatever
/// it displaced so the caller can stop that encoder too. Replacement is not
/// left to the superseded play's tail: that tail races this registration, and
/// after it loses the race `take_active_transcode` correctly refuses it.
pub(crate) fn register_active_transcode(
    slot: &ActiveTranscodeSlot,
    source: &std::sync::Arc<dyn MediaSource>,
    session: String,
) -> Option<ActiveTranscode> {
    slot.lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(ActiveTranscode {
            source: source.clone(),
            session,
        })
}

/// Claim the record for exactly this session. Session-matched so a newer play's
/// encoder survives an older play's end callback, and `take` so exactly one of
/// the tail, the failure path, and the exit sweep can ever stop a given session.
pub(crate) fn take_active_transcode(
    slot: &ActiveTranscodeSlot,
    session: &str,
) -> Option<ActiveTranscode> {
    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    if guard
        .as_ref()
        .is_some_and(|active| active.session == session)
    {
        guard.take()
    } else {
        None
    }
}

/// Claim whatever is registered, whatever its session. Only the exit sweep may
/// do this: it is the last code that will ever run, so leaving a record behind
/// means leaving an encoder running.
pub(crate) fn take_any_active_transcode(slot: &ActiveTranscodeSlot) -> Option<ActiveTranscode> {
    slot.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Stop one transcode, awaited to completion or to its deadline.
pub(crate) async fn stop_transcode_record(record: ActiveTranscode) {
    let _ = tokio::time::timeout(
        TRANSCODE_TEARDOWN_TIMEOUT,
        record.source.stop_transcode(&record.session),
    )
    .await;
}

/// The same teardown for callers that are plain threads outside any runtime —
/// the tracker tail and the exit sweep. Both must not return until the DELETE
/// has been attempted, which is the whole point: a detached task there can die
/// with the process. Runs on the app's own runtime so the provider's pooled
/// HTTP connections stay on the reactor that created them.
pub(crate) fn stop_transcode_record_blocking(record: ActiveTranscode) {
    tauri::async_runtime::block_on(stop_transcode_record(record));
}

/// Joins mpv's clean-EOF observation with the matching tracker's completed
/// final write. The dispatcher receives a UUID only after both happened, so
/// auto-advance cannot overtake recents/server progress and a stale EOF cannot
/// advance a newer playlist cursor.
#[derive(Default)]
pub(crate) struct PlaybackAdvance {
    signals: std::sync::Mutex<PlaybackSignals>,
    changed: tokio::sync::Notify,
}

#[derive(Debug, Clone)]
pub(crate) struct PlaylistCursor {
    owner: PlaylistOwner,
    playlist_id: String,
    entry_id: String,
    index: usize,
    session_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlaylistOwner {
    Vela,
    Server,
}

#[derive(Debug, Clone)]
struct PlaylistLocation {
    owner: PlaylistOwner,
    playlist_id: String,
    entry_id: String,
    index: usize,
}

#[derive(Debug)]
struct PlayFailure {
    message: String,
    kind: PlayFailureKind,
    /// The play's session had been installed and its launch failed:
    /// `install_and_launch` has then already decided whether the run is over
    /// and told the page (review finding pc-2), so nobody else does.
    launched: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayFailureKind {
    Unavailable,
    Superseded,
    Fatal,
}

impl PlayFailure {
    fn unavailable(message: String) -> Self {
        Self {
            message,
            kind: PlayFailureKind::Unavailable,
            launched: false,
        }
    }

    fn superseded() -> Self {
        Self {
            message: "playback request was superseded".to_string(),
            kind: PlayFailureKind::Superseded,
            launched: false,
        }
    }

    fn fatal(message: String) -> Self {
        Self {
            message,
            kind: PlayFailureKind::Fatal,
            launched: false,
        }
    }

    /// A launch that failed after its session was installed
    /// (`install_and_launch`).
    fn launch_failed(message: String) -> Self {
        Self {
            launched: true,
            ..Self::fatal(message)
        }
    }
}

impl PlaybackAdvance {
    pub(crate) fn mark_eof(&self, session_id: String) {
        let mut signals = self
            .signals
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if !signals.eof.contains(&session_id) {
            if signals.eof.len() == MAX_PLAYBACK_SIGNALS {
                // Make room among the held entries, preserving joined work
                // ahead of sightings that have no tracker end yet.
                let index = signals.eof.iter().position(|session| {
                    !signals.ended.iter().any(|ended| ended.session_id == *session)
                }).unwrap_or(0);
                signals.eof.remove(index);
                // The EOF watcher has no app handle. Keep any newly orphaned
                // completion in `ended`: the next mark_ended sends its owed
                // report, outside this lock, even if it also evicts that end.
            }
            signals.eof.push_back(session_id);
        }
        drop(signals);
        self.changed.notify_one();
    }

    /// Whether mpv has reported a clean end of file for `session_id` that has
    /// not yet been joined with its tracker's end.
    pub(crate) fn saw_eof(&self, session_id: &str) -> bool {
        self.signals
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .eof
            .iter()
            .any(|held| held == session_id)
    }

    fn mark_ended(&self, completion: PlaybackCompletion, mut report: impl FnMut(serde_json::Value)) {
        let mut reports = Vec::new();
        let mut signals = self
            .signals
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if !signals
            .ended
            .iter()
            .any(|held| held.session_id == completion.session_id)
        {
            if signals.ended.len() == MAX_PLAYBACK_SIGNALS {
                let index = signals.ended.iter().position(|ended| {
                    !signals.eof.contains(&ended.session_id)
                }).unwrap_or(0);
                if let Some(orphan) = signals.ended.remove(index) {
                    if !orphan.first_report_sent {
                        reports.push(first_clean_end_report(&orphan));
                    }
                }
            }
            signals.ended.push_back(completion);
        }
        // An EOF may have been evicted after the tracker saw it, either before
        // or after mark_ended. Such an end cannot reach the dispatcher now.
        // Set ownership under the join lock, retaining the end for a late EOF.
        let PlaybackSignals { eof, ended } = &mut *signals;
        for orphan in ended {
            if !orphan.first_report_sent && !eof.contains(&orphan.session_id) {
                orphan.first_report_sent = true;
                reports.push(first_clean_end_report(orphan));
            }
        }
        drop(signals);
        for payload in reports {
            report(payload);
        }
        self.changed.notify_one();
    }

    fn take_ready(&self) -> Option<PlaybackCompletion> {
        let mut signals = self
            .signals
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let eof_index = signals.eof.iter().position(|session| {
            signals
                .ended
                .iter()
                .any(|ended| ended.session_id == *session)
        })?;
        let session = signals.eof.remove(eof_index)?;
        let ended_index = signals
            .ended
            .iter()
            .position(|ended| ended.session_id == session)?;
        signals.ended.remove(ended_index)
    }

    pub(crate) async fn next(&self) -> PlaybackCompletion {
        loop {
            let changed = self.changed.notified();
            if let Some(session) = self.take_ready() {
                return session;
            }
            changed.await;
        }
    }
}

/// Whether a play's end, as its tracker reports it, is the end of its run:
/// no further play of the run is coming. What follows a clean end of file
/// is decided by the completion dispatcher, not here. A play that is no
/// longer the active one has been replaced: its successor is installed
/// before it is stopped (a step-down, a play the backend or the user
/// started). Should that successor then fail to start, the launch tells the
/// page itself when the run is over (`install_and_launch`). Any other end (an
/// error, a quit that was not the page's, mpv dying) ends the run.
fn end_is_run_over(clean_eof: bool, active_session: Option<&str>, ended_session: &str) -> bool {
    !clean_eof && active_session.is_none_or(|active| active == ended_session)
}

/// A tracker's verdict on its play's end (`end_is_run_over`), on what the
/// active session is when it reports. Taken on the tracker's own thread, a
/// plain thread outside any runtime, so the lock is waited for with
/// `blocking_lock`, and held only to read it.
fn tracker_end_is_run_over(state: &AppState, clean_eof: bool, ended_session: &str) -> bool {
    let active = state.active_playback_session.blocking_lock();
    end_is_run_over(clean_eof, active.as_deref(), ended_session)
}

fn cursor_matches_session(cursor: Option<&PlaylistCursor>, session_id: &str) -> bool {
    cursor.is_some_and(|current| current.session_id == session_id)
}

fn expected_session_matches(active: Option<&str>, expected: Option<&str>) -> bool {
    expected.is_none_or(|expected| active == Some(expected))
}

/// How the last external play's mpv window was left, for the next play,
/// manual or automatic. An embedded play in between changes nothing: it has
/// no mpv window. No external play yet in this run inherits nothing.
fn inherited_window_state(record: &PlaybackWindowRecord) -> playback::PlaybackWindowState {
    record
        .last_external()
        .map(|last| last.observation.snapshot())
        .unwrap_or_default()
}

/// What a play that has ended hands to the settings to remember: the player
/// that ran it, how it left its window, and the screen. Only while it is
/// still the last play that started in mpv's own window, the one the next
/// mpv window of this run opens from (`opening_window`), so that the next run
/// opens as this one would have gone on. An end callback can run late (after
/// a slow final check-in with the server): when a newer external play has
/// started by then, its window is the one to remember, at its own end, and
/// nothing is saved; when only embedded plays have started since, this is
/// still the window to remember, and it is saved (review finding pw-6). An
/// embedded play has no window of its own, so its end saves nothing.
fn window_to_remember(
    record: &PlaybackWindowRecord,
    session_id: &str,
) -> Option<(
    crate::player::PlayerKind,
    playback::PlaybackWindowState,
    Option<String>,
)> {
    record
        .last_external()
        .filter(|last| last.session_id == session_id)
        .map(|last| {
            (
                last.player,
                last.observation.snapshot(),
                last.observation.display_snapshot().screen_name().cloned(),
            )
        })
}

/// One change to the settings, run by `config::update` inside its serialized
/// load, change and save; passed in this form so that a test can run it
/// against settings of its own, and step in before it runs.
type SettingsChange<'a> = Box<dyn FnOnce(&mut config::AppConfig) -> Result<(), String> + 'a>;

/// Run INSIDE a settings change: hand to the settings the window of the play
/// `session_id`, or of the last external play when `None`, while that play is
/// still the last external one (`window_to_remember`). Returns whether the
/// stored window changed.
///
/// Both questions, whether the play is still the last external one and how its window
/// was left, are answered here, under the settings lock, and not before it
/// was waited for (review finding pw-5): a write that waited for the lock
/// writes what is true when it runs, so a play's end and Vela's exit, in
/// either order, cannot replace a later look at a window with an earlier
/// one, and an older play's end cannot write over a newer play's window.
/// The record's lock (and the observation's, inside it) is held only to
/// look, never across the settings file being written. Lock order: the
/// settings lock, then the record, then the observation; nothing that holds
/// the record or an observation takes the settings lock.
fn remember_window_in(
    cfg: &mut config::AppConfig,
    record: &std::sync::Mutex<PlaybackWindowRecord>,
    session_id: Option<&str>,
) -> bool {
    let ended = {
        let record = record.lock().unwrap_or_else(|e| e.into_inner());
        match session_id {
            Some(session_id) => window_to_remember(&record, session_id),
            None => record
                .last_external()
                .and_then(|last| window_to_remember(&record, &last.session_id)),
        }
    };
    ended.is_some_and(|(player, window, screen)| {
        config::remember_mpv_window(cfg, player, window, screen.as_deref())
    })
}

/// What a play's end writes, in ONE settings change: `finish` (its recents
/// stamp) and, while it is still the last external play, its window
/// (`remember_window_in`, which decides that inside the change).
fn write_play_end<'a>(
    update: impl FnOnce(SettingsChange<'a>) -> Result<(), String>,
    record: &'a std::sync::Mutex<PlaybackWindowRecord>,
    session_id: &'a str,
    finish: impl FnOnce(&mut config::AppConfig) + 'a,
) -> Result<(), String> {
    update(Box::new(move |cfg| {
        finish(cfg);
        remember_window_in(cfg, record, Some(session_id));
        Ok(())
    }))
}

/// When Vela quits, the last external play's window is kept for the next run,
/// under the same rules as at the end of a play. A play still showing when Vela
/// quits, or one whose end still waits on its final check-in with the server,
/// would otherwise never hand it over: the process ends before that play's
/// end callback runs. The settings are written only when the stored window
/// changes, so quitting after a play's end has stored it writes nothing.
///
/// Quitting never waits for this without limit (review finding pw-4): it
/// runs on a thread of its own, and the exit waits for it at most
/// `EXIT_WINDOW_HANDOVER_LIMIT` before it lets the process go
/// (`hand_over_within`).
///
/// Before it looks at the window, the hand-over waits, on that same thread,
/// for the last external play's window-state reader to finish, at most
/// `EXIT_READER_DRAIN_LIMIT` (review finding pw-8). The exit handler has
/// just killed that play's mpv, so a connected reader reads what mpv had
/// already sent and then the end of its connection; without the wait, a
/// change mpv had sent and the reader had not yet applied was lost. There is
/// no wait when there has been no play in mpv's own window this run, when
/// its reader has finished already, or when an earlier pass of this exit has
/// given up on it (the exit handler runs on both `ExitRequested` and `Exit`).
///
/// The wait is the whole `EXIT_READER_DRAIN_LIMIT`, on the first pass only,
/// whenever that reader is still running when Vela quits: while it is still
/// trying to connect (mpv started moments before, or mpv never made its
/// socket; the stop flag set after the hand-over ends those tries), and
/// when the kill did not end the mpv it reads from, as when `mpv_path` names
/// a program that starts mpv under itself and the kill ends only that
/// program (the reader then reads on from a live mpv).
pub(crate) fn remember_window_on_exit(latest: &std::sync::Arc<std::sync::Mutex<PlaybackWindowRecord>>) {
    hand_over_window_on_exit(
        latest.clone(),
        EXIT_WINDOW_HANDOVER_LIMIT,
        EXIT_READER_DRAIN_LIMIT,
        config::load_config,
        |change| config::update(change),
    );
}

/// How long quitting waits for the last external play's window to reach the
/// settings: short, like the wait for embedded plays beside it in the exit
/// handler. The write waits for the settings lock, which another Vela can
/// hold, and for the disk. The wait for the reader is inside it.
const EXIT_WINDOW_HANDOVER_LIMIT: Duration = Duration::from_secs(2);

/// How long the exit's hand-over waits for the last external play's reader
/// to finish. A connected reader of a killed mpv has only what is already in
/// the socket left to read, which takes it well under a millisecond; this is
/// for a machine under load, and leaves most of `EXIT_WINDOW_HANDOVER_LIMIT`
/// to the settings write.
const EXIT_READER_DRAIN_LIMIT: Duration = Duration::from_millis(500);
const _: () = assert!(EXIT_READER_DRAIN_LIMIT.as_millis() < EXIT_WINDOW_HANDOVER_LIMIT.as_millis());

/// `remember_window_on_exit` with its limits and the settings read and write
/// passed in: the reader's wait, then the hand-over, both on the hand-over's
/// own thread and both within `limit`. Returns whether it finished in time.
fn hand_over_window_on_exit(
    latest: std::sync::Arc<std::sync::Mutex<PlaybackWindowRecord>>,
    limit: Duration,
    reader_limit: Duration,
    load: impl FnOnce() -> std::io::Result<config::AppConfig> + Send + 'static,
    update: impl for<'a> FnOnce(SettingsChange<'a>) -> Result<(), String> + Send + 'static,
) -> bool {
    hand_over_within(limit, move || {
        wait_for_last_external_reader(&latest, reader_limit);
        remember_window_on_exit_with(&latest, load, update);
    })
}

/// Wait at most `limit` for the reader of the last play in mpv's own window
/// to finish. The record's lock is held only to find that play, never while
/// waiting.
fn wait_for_last_external_reader(
    record: &std::sync::Mutex<PlaybackWindowRecord>,
    limit: Duration,
) -> playback::ReaderWait {
    let observation = record
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .last_external()
        .map(|last| last.observation.clone());
    observation.map_or(playback::ReaderWait::NoReader, |observation| {
        observation.wait_for_reader(limit)
    })
}

/// Run `hand_over` on a thread of its own and wait for it at most `limit`.
/// Returns whether it finished in time. When it has not, the caller goes on
/// and the process can end while it still waits or writes: the settings file
/// is replaced only by renaming a complete temporary file over it
/// (`storage::save_json`, through `config::update`), so a write cut off by the
/// process ending leaves the old file whole.
fn hand_over_within(limit: Duration, hand_over: impl FnOnce() + Send + 'static) -> bool {
    let (done, finished) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new()
        .name("vela-exit-window".to_string())
        .spawn(move || {
            hand_over();
            let _ = done.send(());
        });
    started.is_ok() && finished.recv_timeout(limit).is_ok()
}

/// `remember_window_on_exit` with the settings read and the settings write
/// passed in, so a test can see when quitting writes and when it does not.
/// The read only spares a write that would change nothing; what is written
/// is decided again inside the write (`remember_window_in`).
fn remember_window_on_exit_with<'a>(
    latest: &'a std::sync::Mutex<PlaybackWindowRecord>,
    load: impl FnOnce() -> std::io::Result<config::AppConfig>,
    update: impl FnOnce(SettingsChange<'a>) -> Result<(), String>,
) {
    // Settings that cannot be read are left alone; the write below would
    // refuse them too.
    let changes = match load() {
        Ok(mut cfg) => remember_window_in(&mut cfg, latest, None),
        Err(_) => false,
    };
    if changes {
        let _ = update(Box::new(move |cfg| {
            remember_window_in(cfg, latest, None);
            Ok(())
        }));
    }
}

/// How a play opens its mpv window: as the last external play of this run
/// left it, or, when there has been none, as `first_of_run` says. What this
/// run observed always wins over the setting, and embedded plays in between
/// do not make the setting apply again (review finding pw-6). The screen it
/// opens on is not decided here but by the same rule (`screen_for_play`):
/// for a Compatible choice with the play's copy, for any other at the
/// launch, after the stream is resolved (`screen_at_launch`).
fn opening_window(
    record: &PlaybackWindowRecord,
    first_of_run: playback::PlaybackWindowState,
) -> playback::PlaybackWindowState {
    if record.last_external().is_some() {
        inherited_window_state(record)
    } else {
        first_of_run
    }
}

async fn validate_playback_session(state: &AppState, expected_session: Option<&str>) -> bool {
    let active = state.active_playback_session.lock().await;
    expected_session_matches(active.as_deref(), expected_session)
}

async fn install_playback_session(
    state: &AppState,
    new_session: &str,
    item: &ItemDto,
    run_kind: Option<PlaybackRunKind>,
    affinity_source_id: Option<String>,
) {
    *state.active_playback_session.lock().await = Some(new_session.to_string());
    *state.active_playback_item.lock().await = Some((new_session.to_string(), item.clone()));
    *state.playback_run.lock().await = run_kind.map(|kind| PlaybackRunState {
        session_id: new_session.to_string(),
        kind,
        affinity_source_id,
    });
}

/// Whether a launch that failed, once undone, owes the page the report that
/// the run is over (review finding pc-2): nothing is playing, no play is
/// active, and the page holds the player's fullscreen. Decided from the state
/// of the app alone, never from which plays have reported their ends.
fn failed_launch_ends_run(nothing_playing: bool, play_active: bool, fullscreen_held: bool) -> bool {
    nothing_playing && !play_active && fullscreen_held
}

/// Whether nothing is playing after a launch failed. `before` is the player
/// that was in the slot before the launch was installed. Only that player,
/// still in the slot and not ended, is still playing: the launch failed
/// before stopping it. Anything else means nothing plays: the slot empty
/// (the launch took the old player out and stopped it, or the reaper emptied
/// it), the old player ended, or a player the launch started and stopped
/// again when it could not start its tracking (`playback::play` leaves that
/// one in the slot, told to stop). Asked with the slot's lock held.
fn nothing_playing(slot: &mut Option<crate::player::PlayerHandle>, before: Option<u64>) -> bool {
    match slot.as_mut() {
        None => true,
        Some(player) => {
            Some(player.serial()) != before || matches!(player.has_ended(), Ok(true))
        }
    }
}

/// Undo a launch that failed after its session was installed. Runs on the
/// async command task; each lock is taken alone.
async fn undo_failed_launch(
    state: &AppState,
    session_id: &str,
    transcode_session: Option<&str>,
    previous_cursor: Option<PlaylistCursor>,
) {
    // mpv never started, so no tracker tail will ever run: this is the
    // only chance to stop what the resolve already committed us to.
    if let Some(session) = transcode_session {
        if let Some(record) = take_active_transcode(&state.active_transcode, session) {
            stop_transcode_record(record).await;
        }
    }
    // The old player has already been terminated. Restore its cursor
    // bookkeeping for the established failure contract, but never
    // re-authorize its dead session for delayed continuation work.
    clear_playback_session_if(state, session_id).await;
    let mut cursor = state.playlist_cursor.lock().await;
    if cursor
        .as_ref()
        .is_none_or(|current| current.session_id == session_id)
    {
        *cursor = previous_cursor;
    }
}

/// After a launch failed and was undone: when the run is over by then
/// (`failed_launch_ends_run`), give `report_end` the one report that says so,
/// naming the session whose view the page is showing, or this launch's own
/// when no view is showing. The page leaves its fullscreen on it. Whether
/// anything plays and whether the page holds fullscreen are read under the
/// slot's lock, which `player_fullscreen` also holds when it sets that claim.
/// With the real launch that togetherness carries no weight: once nothing
/// plays, nothing in the slot is a running embedded play, so no claim can be
/// set between the two reads, and a claim given up between them only sends a
/// report the page then ignores. The report is given with the view record's
/// lock held (`ViewRecord::report`), the lock the view's own events are sent
/// under, so no opening or closing comes between the name it reads and the
/// report. No lock is held across an await. Ids and a flag only.
async fn report_failed_launch_end(
    state: &AppState,
    session_id: &str,
    before: Option<u64>,
    report_end: &mut impl FnMut(serde_json::Value),
) {
    let (nothing_playing, fullscreen_held) = {
        let mut slot = state.current_child.lock().unwrap_or_else(|e| e.into_inner());
        (
            nothing_playing(&mut slot, before),
            state.player_fullscreen_held.load(Ordering::SeqCst),
        )
    };
    let play_active = state.active_playback_session.lock().await.is_some();
    if failed_launch_ends_run(nothing_playing, play_active, fullscreen_held) {
        state.player_view.report(session_id, |session| {
            report_end(serde_json::json!({
                "sessionId": session,
                "runOver": true,
            }))
        });
    }
}

/// Whether a source choice the run awaited, once it has been dealt with
/// without starting a play (cancelled, or chosen and then refused or failed
/// before its play was installed), leaves the run over
/// (review finding pc-2): nothing is playing, no choice is still waiting, and
/// the page holds the player's fullscreen. While a choice waits, the page
/// keeps fullscreen (the dispatcher said a successor is coming), so its end
/// is a moment the run can end. The callers check that the run awaited it.
fn choice_end_ends_run(nothing_playing: bool, choice_pending: bool, fullscreen_held: bool) -> bool {
    nothing_playing && !choice_pending && fullscreen_held
}

/// Whether nothing is playing now: the slot is empty, or its player has
/// ended. Asked with the slot's lock held and under the play lock, so no
/// launch is under way. A player that has been told to stop and has not yet
/// ended counts as playing (only a launch that failed leaves one, and that
/// launch has made its own report).
fn nothing_plays_now(slot: &mut Option<crate::player::PlayerHandle>) -> bool {
    slot.as_mut()
        .is_none_or(|player| matches!(player.has_ended(), Ok(true)))
}

/// After a source choice the run awaited was dealt with without starting a
/// play: when the run is over by then (`choice_end_ends_run`), give `report_end`
/// the one report that says so, naming the session whose view the page is showing,
/// or `own` when no view is showing (the page then leaves whatever the name).
/// Runs on the async command task under the play lock: the slot's lock is
/// taken alone and let go of before the choices' lock is awaited, and the
/// report is given under the view record's lock, as a failed launch's is.
/// Ids and a flag only.
async fn report_choice_end(
    state: &AppState,
    own: &str,
    report_end: &mut impl FnMut(serde_json::Value),
) {
    let (nothing_playing, fullscreen_held) = {
        let mut slot = state.current_child.lock().unwrap_or_else(|e| e.into_inner());
        (
            nothing_plays_now(&mut slot),
            state.player_fullscreen_held.load(Ordering::SeqCst),
        )
    };
    let choice_pending = state.playback_choices.lock().await.has_pending(Instant::now());
    if choice_end_ends_run(nothing_playing, choice_pending, fullscreen_held) {
        state.player_view.report(own, |session| {
            report_end(serde_json::json!({
                "sessionId": session,
                "runOver": true,
            }))
        });
    }
}

/// The session a choice's end names when no view shows: the play the choice
/// was to follow, or the choice's own play.
fn choice_own_session(pending: &PendingPlaybackChoice) -> String {
    pending
        .replace_session
        .clone()
        .unwrap_or_else(|| pending.session_id.clone())
}

/// Cancel a source choice, under the play lock, and then report the end of
/// the run if the run awaited that choice and is now over (`report_choice_end`).
/// A manual choice the dispatcher has not met, or a choice no longer held
/// (expired or cleared), reports nothing. Answers whether it was still held.
async fn cancel_choice(
    state: &AppState,
    request_id: &str,
    mut report_end: impl FnMut(serde_json::Value),
) -> bool {
    let _play = state.play_lock.lock().await;
    let taken = state
        .playback_choices
        .lock()
        .await
        .take_at(request_id, Instant::now());
    let Some(pending) = taken else {
        return false;
    };
    if let Some(expected) = pending.replace_session.as_deref() {
        clear_playlist_cursor_if(state, expected).await;
        let mut run = state.playback_run.lock().await;
        if run.as_ref().is_some_and(|run| run.session_id == expected) {
            *run = None;
        }
    }
    if pending.run_waiting {
        report_choice_end(state, &choice_own_session(&pending), &mut report_end).await;
    }
    true
}

/// Resolve a source choice with `source_id`, under the play lock: `play`
/// starts the chosen play (the real command passes `play_by_key_locked`).
/// When a held choice does not start a play (the source was not offered, the
/// play was refused or failed before its session was installed), the end of
/// the run is reported only if the run awaited it and is now over
/// (`report_choice_end`). An expired choice reports nothing.
/// A launch that failed after its session was
/// installed has already made that report itself (`PlayFailure::launched`).
async fn resolve_choice<P, F>(
    state: &AppState,
    request_id: &str,
    source_id: &str,
    play: P,
    mut report_end: impl FnMut(serde_json::Value),
) -> Result<PlayCommandResult, String>
where
    P: FnOnce(PendingPlaybackChoice, String) -> F,
    F: std::future::Future<Output = Result<PlayCommandResult, PlayFailure>>,
{
    let _play = state.play_lock.lock().await;
    let taken = state
        .playback_choices
        .lock()
        .await
        .take_at(request_id, Instant::now());
    let Some(pending) = taken else {
        return Err("this source choice expired or was superseded".to_string());
    };
    let run_waiting = pending.run_waiting;
    let own = choice_own_session(&pending);
    if !pending
        .request
        .choices
        .iter()
        .any(|choice| choice.source_id == source_id)
    {
        if run_waiting {
            report_choice_end(state, &own, &mut report_end).await;
        }
        return Err("that source was not offered for this playback request".to_string());
    }
    let result = play(pending, source_id.to_string()).await;
    let started_or_reported = match &result {
        Ok(PlayCommandResult::Started { .. }) => true,
        Err(failure) => failure.launched,
        Ok(_) => false,
    };
    if run_waiting && !started_or_reported {
        report_choice_end(state, &own, &mut report_end).await;
    }
    match result {
        Ok(result) => Ok(result),
        Err(failure) if failure.kind == PlayFailureKind::Superseded => {
            Ok(PlayCommandResult::Superseded)
        }
        Err(failure) => Err(failure.message),
    }
}

/// What a play installs in the app's state while it starts.
struct PlayInstall<'a> {
    session_id: &'a str,
    item: &'a ItemDto,
    run_kind: Option<PlaybackRunKind>,
    affinity_source_id: Option<String>,
    cursor: Option<PlaylistCursor>,
    transcode_session: Option<&'a str>,
}

/// Install a play and start it, all under the play lock: note which player
/// is in the slot, move the playlist position, install the session, then run
/// `launch` (which stops the previous player and starts this one). When the
/// launch fails, everything installed is undone here, the one place that does
/// it (review finding sel-1), and then, when nothing is playing, no play is
/// active and the page holds the player's fullscreen, `report_end` is given
/// the report that the run is over (review finding pc-2). A play that
/// started is followed by its own reports.
async fn install_and_launch<L>(
    state: &AppState,
    install: PlayInstall<'_>,
    launch: L,
    mut report_end: impl FnMut(serde_json::Value),
) -> Result<std::sync::Arc<std::sync::atomic::AtomicBool>, String>
where
    L: std::future::Future<Output = Result<std::sync::Arc<std::sync::atomic::AtomicBool>, String>>,
{
    // The player `launch` will stop, read before anything of this play is
    // installed (under the play lock, no other launch runs).
    let before = state
        .current_child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(crate::player::PlayerHandle::serial);
    let previous_cursor = {
        let mut cursor = state.playlist_cursor.lock().await;
        std::mem::replace(&mut *cursor, install.cursor)
    };
    install_playback_session(
        state,
        install.session_id,
        install.item,
        install.run_kind,
        install.affinity_source_id,
    )
    .await;
    match launch.await {
        Ok(stop) => Ok(stop),
        Err(message) => {
            undo_failed_launch(
                state,
                install.session_id,
                install.transcode_session,
                previous_cursor,
            )
            .await;
            report_failed_launch_end(state, install.session_id, before, &mut report_end).await;
            Err(message)
        }
    }
}

/// Send the page a `playback-ended` the backend owes it from the state of the
/// app: a launch that failed (`install_and_launch`), or a source choice that
/// ended without a play (`report_choice_end`). Runs on the async command's
/// task, inside
/// `ViewRecord::report` and so with the view record's lock held (a plain
/// lock, never across an await): it must only send. The payload is ids and a
/// flag only.
fn report_playback_ended(state: &AppState, end: serde_json::Value) {
    if let Some(app) = state.app_handle.get() {
        use tauri::Emitter;
        let _ = app.emit("playback-ended", end);
    }
}

async fn clear_playback_session_if(state: &AppState, expected_session: &str) {
    let mut active = state.active_playback_session.lock().await;
    if active.as_deref() == Some(expected_session) {
        *active = None;
        let mut item = state.active_playback_item.lock().await;
        if item
            .as_ref()
            .is_some_and(|(session, _)| session == expected_session)
        {
            *item = None;
        }
        let mut player = state.active_playback_player.lock().await;
        if player
            .as_ref()
            .is_some_and(|(session, _)| session == expected_session)
        {
            *player = None;
        }
        let mut run = state.playback_run.lock().await;
        if run
            .as_ref()
            .is_some_and(|run| run.session_id == expected_session)
        {
            *run = None;
        }
    }
}

async fn active_session_matches(state: &AppState, session_id: &str) -> bool {
    state.active_playback_session.lock().await.as_deref() == Some(session_id)
}

/// Keep only recents whose source still exists. An entry from a removed
/// source (e.g. the local/SMB/SSH family removed 2026-07-08) would render a
/// hero card whose Play can only error — the dead-end the UX rulings forbid.
/// Read-time filtering only: the config entries are preserved untouched, so
/// a rollback build still sees them.
fn filter_live_recents(items: Vec<ItemDto>, live_source_ids: &[String]) -> Vec<ItemDto> {
    items
        .into_iter()
        .filter(|i| live_source_ids.contains(&i.source_id))
        .collect()
}

/// Vela's "recently played and not finished" list, newest first — the hero
/// cover-flow's primary feed. Entries from removed sources are filtered out
/// at read time (see `filter_live_recents`).
#[tauri::command]
pub async fn get_recents(state: State<'_, AppState>) -> Result<Vec<ItemDto>, String> {
    let cfg =
        config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    let live = state.registry.lock().await.ids();
    Ok(filter_live_recents(crate::recents::list(&cfg), &live))
}

/// Remove an item from the Continue Watching flow: drop the recents entry,
/// tombstone the key (so a server hub that still carries it stays
/// suppressed), and best-effort ask the backend to remove it server-side
/// (Plex). The tombstone clears if the item is played again.
#[tauri::command]
pub async fn remove_from_continue(
    rating_key: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    // hide() tombstones the entry's full identity set and reports which key
    // the server actually owns (a merged item's watch key when present).
    let key = rating_key.clone();
    let server_key = config::update(move |cfg| Ok(crate::recents::hide(cfg, &key)))?;
    // Server-side removal is best-effort: the tombstone above already
    // guarantees the UX, and an unroutable key (source removed) is fine.
    // Route in its own statement so the registry guard drops BEFORE the
    // network call — an if-let scrutinee would hold the lock across the
    // await and stall every registry user behind a slow server.
    let routed = state.registry.lock().await.route(&server_key);
    if let Ok((src, raw)) = routed {
        let _ = src.remove_from_continue(&raw).await;
    }
    Ok(())
}

/// Rating keys the user removed from Continue Watching — the hero merge
/// filters these out of both feeds.
#[tauri::command]
pub async fn get_continue_tombstones() -> Result<Vec<String>, String> {
    let cfg =
        config::load_config().map_err(|_| "could not read Vela settings".to_string())?;
    Ok(cfg.hidden_from_continue.clone())
}

/// Internal helper: kill any prior player, route+resolve, and launch the new mpv.
/// All play contexts use the same lock discipline regardless of trigger.
struct PlaybackSelection {
    source_id: String,
    raw_item_key: String,
    version_id: Option<String>,
    item: ItemDto,
    /// The player the play will run in, and why not the one asked for when
    /// it falls back (`select_playback_version`): decided with the settings
    /// the copy was chosen with, before the copy was ranked for its screen.
    player: crate::player::PlayerChoice,
    /// Where the play is shown: the output a Compatible copy was ranked for,
    /// or, for any other choice, to be decided at the launch
    /// (`PlayDestination`).
    screen: PlayDestination,
}

/// Where a play is shown, as its choice of copy hands it to the launch
/// (review findings pw-1 and pw-2; third review of pw-1, comment 5). Only a
/// Compatible choice ranks for a screen, so only it fixes the screen before
/// the stream is resolved; every other play's screen is decided after
/// resolution, as the plan's Slice 1 promises, so that a report from the
/// player before arriving meanwhile still counts.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PlayDestination {
    /// A Compatible copy was ranked for this output, by name, decided once
    /// before the copy was chosen (`screen_for_play`). The launch asks for
    /// it and looks at no screen again, whichever player ends up running the
    /// play. The name and its provenance travel together; the name is `None`
    /// only when not even the screen holding Vela's window has a name.
    RankedFor(PlayScreen),
    /// No copy was ranked for a screen (Best, Fastest, Ask, or nothing to
    /// rank): the launch decides the screen once the stream is resolved
    /// (`screen_at_launch`).
    DecidedAtLaunch,
}

/// The screen a play is to be shown on, decided once (`screen_for_play`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PlayScreen {
    /// The output, by name.
    name: Option<String>,
    /// Whether this is a remembered placement or Vela's overridable default.
    source: playback::ScreenSource,
    /// The play's observation the name was taken from, if it was: its size
    /// counts as the output's size for the ranking (`display::profile_basis`).
    observed: Option<display::ObservedDisplay>,
}

/// The screen a play is shown on (review findings pw-1 and pw-2). The one
/// place it is decided; everything after uses what this returns.
///
/// For a play in mpv's own window: the screen the last external play's window
/// was observed on; while this run has had none, the screen saved for the
/// first window of a run, when the player window setting uses it
/// (`saved_first_screen`). For a play in the embedded player, which is drawn
/// in Vela's window: the screen holding Vela's window, except that the exact
/// automatic successor of an embedded play keeps that play's observed screen.
/// A name that is not connected now is passed over; what is left is the
/// screen holding Vela's window, by name.
fn screen_for_play(
    record: &PlaybackWindowRecord,
    replace_session: Option<&str>,
    upcoming: crate::player::PlayerKind,
    saved_first_screen: Option<&str>,
    screens: &display::Screens,
) -> PlayScreen {
    let observed = |session: &PlaybackWindowSession| {
        let display = session.observation.display_snapshot();
        display.screen_name().cloned().map(|name| PlayScreen {
            name: Some(name),
            source: playback::ScreenSource::Remembered,
            observed: Some(display),
        })
    };
    let wanted = match upcoming {
        crate::player::PlayerKind::External => match record.last_external() {
            Some(last) => observed(last),
            None => saved_first_screen.map(|name| PlayScreen {
                name: Some(name.to_string()),
                source: playback::ScreenSource::Remembered,
                observed: None,
            }),
        },
        crate::player::PlayerKind::Embedded => record
            .latest()
            .filter(|latest| {
                latest.player == crate::player::PlayerKind::Embedded
                    && replace_session == Some(latest.session_id.as_str())
            })
            .and_then(observed),
    };
    wanted
        .filter(|wanted| {
            wanted
                .name
                .as_deref()
                .is_some_and(|name| screens.is_connected(name))
        })
        .unwrap_or_else(|| PlayScreen {
            name: screens.velas.clone(),
            source: playback::ScreenSource::Fallback,
            observed: None,
        })
}

/// How a choice of copy ranks: for a decided screen, or by a policy that
/// looks at no screen.
enum Ranking {
    /// A Compatible ranking for `target`, the profile of the decided
    /// `screen`.
    ForScreen {
        screen: PlayScreen,
        target: crate::selection::CompatibilityTarget,
    },
    /// Any other ranking (Best, Fastest, or Compatible with no screen to
    /// rank for, which ranks as Best).
    ByPolicy(crate::selection::PlaybackSourcePolicy),
}

/// The copy a play gets, and where it is shown: the candidates ranked, and,
/// for a ranking for a screen, that screen; otherwise the screen is left to
/// the launch. What `select_playback_version` ranks with, kept apart so that
/// a test can run it (review finding pw-2).
fn rank_and_place(
    candidates: &mut [crate::selection::PlaybackCandidate],
    ranking: Ranking,
) -> Option<(crate::selection::PlaybackCandidate, PlayDestination)> {
    let (policy, target, destination) = match ranking {
        Ranking::ForScreen { screen, target } => (
            crate::selection::PlaybackSourcePolicy::Compatible,
            Some(target),
            PlayDestination::RankedFor(screen),
        ),
        Ranking::ByPolicy(policy) => (policy, None, PlayDestination::DecidedAtLaunch),
    };
    crate::selection::rank_candidates(candidates, policy, target);
    candidates
        .first()
        .cloned()
        .map(|winner| (winner, destination))
}

/// The screen the launch asks for (third review of finding pw-1, comment
/// 5). A Compatible copy's screen was decided with it, before the stream was
/// resolved, and nothing is looked at again; any other play's screen is
/// decided now, after resolution, by `decide`, once.
async fn screen_at_launch(
    destination: PlayDestination,
    decide: impl AsyncFnOnce() -> PlayScreen,
) -> PlayScreen {
    match destination {
        PlayDestination::RankedFor(screen) => screen,
        PlayDestination::DecidedAtLaunch => decide().await,
    }
}

enum PlaybackSelectionOutcome {
    Ready {
        selection: Box<PlaybackSelection>,
        ask_mode: bool,
    },
    Choice(Vec<PlaybackSourceChoiceDto>),
}

#[derive(Debug, PartialEq, Eq)]
enum AskSourceDecision {
    UseSource(String),
    Prompt,
    NoCandidate,
}

fn playback_backings(item: &ItemDto) -> Vec<BackingRef> {
    let mut backings = item.backing.clone().unwrap_or_default();
    let face = crate::source::backing_ref_of(item);
    if !backings.contains(&face) {
        backings.push(face);
    }
    backings.sort_by(|left, right| {
        left.source_id
            .cmp(&right.source_id)
            .then_with(|| left.rating_key.cmp(&right.rating_key))
    });
    backings.dedup_by(|left, right| {
        left.source_id == right.source_id && left.rating_key == right.rating_key
    });
    backings
}

fn backing_for_namespaced_key(key: &str) -> Option<BackingRef> {
    let (source_id, _) = key.split_once(':')?;
    Some(BackingRef {
        source_id: source_id.to_string(),
        rating_key: key.to_string(),
        parent_rating_key: None,
        grandparent_rating_key: None,
    })
}

fn dedup_watch_backings(backings: &mut Vec<BackingRef>) {
    backings.sort_by(|left, right| {
        left.source_id
            .cmp(&right.source_id)
            .then_with(|| left.rating_key.cmp(&right.rating_key))
    });
    backings.dedup_by(|left, right| {
        left.source_id == right.source_id && left.rating_key == right.rating_key
    });
}

/// Every title identity eligible for a watched-state mutation. Older merged
/// snapshots may carry a distinct watch key without a complete backing list,
/// so preserve it explicitly in addition to the face and backing set.
fn watched_state_backings(item: &ItemDto) -> Vec<BackingRef> {
    let mut backings = playback_backings(item);
    if let Some(watch_backing) = item
        .watch_key
        .as_deref()
        .and_then(backing_for_namespaced_key)
    {
        backings.push(watch_backing);
    }
    dedup_watch_backings(&mut backings);
    backings
}

fn completion_watch_backings(completion: &PlaybackCompletion) -> Vec<BackingRef> {
    let mut backings = completion.watch_backings.clone();
    if let Some(face) = backing_for_namespaced_key(&completion.item_key) {
        backings.push(face);
    }
    if let Some(watch) = completion
        .watch_key
        .as_deref()
        .and_then(backing_for_namespaced_key)
    {
        backings.push(watch);
    }
    dedup_watch_backings(&mut backings);
    backings
}

/// Decide the screen a play is shown on (`screen_for_play`), from what is
/// connected now and the record of the plays before it. `upcoming` is the
/// player whose screen it is: for a Compatible choice the player that will
/// run the play (the one asked for, or mpv's own window when the embedded
/// player cannot run, review finding pw-2); at the launch, mpv's own window,
/// the only player that uses it. `saved_first_screen` is the screen the
/// player window setting saved for the first window of a run. Also returns
/// what was seen of the screens, for the ranking. The screens are looked at
/// before the record is locked, and the record's lock is held only to
/// decide. Called once per play: by a Compatible choice of copy, or else by
/// the launch (`screen_at_launch`).
async fn decide_play_screen(
    state: &AppState,
    replace_session: Option<&str>,
    upcoming: crate::player::PlayerKind,
    saved_first_screen: Option<&str>,
) -> (PlayScreen, display::Screens) {
    let screens = match state.app_handle.get() {
        Some(app) => display::look_at_screens(app).await,
        None => display::Screens::default(),
    };
    let screen = {
        let current = state
            .playback_window_session
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        screen_for_play(
            &current,
            replace_session,
            upcoming,
            saved_first_screen,
            &screens,
        )
    };
    (screen, screens)
}

/// What a Compatible choice ranks for: the profile of the output the play
/// was decided to be shown on (`screen_for_play`), with the user's display
/// overrides on top. `hdr_of` answers the HDR state of the output whose
/// basis it is given. The whole construction is here, so that a test runs
/// it with made-up screens and HDR answers (third review of finding pw-1,
/// comment 6); `compatibility_target` only hands it the system.
async fn compatibility_target_from(
    screen: &PlayScreen,
    screens: &display::Screens,
    overrides: display::DisplayOverrides,
    hdr_of: impl AsyncFnOnce(&display::ProfileBasis) -> display::HdrState,
) -> crate::selection::CompatibilityTarget {
    let basis = display::profile_basis(screen.name.as_deref(), screen.observed.as_ref(), screens);
    let hdr = hdr_of(&basis).await;
    let effective = display::apply_overrides(&display::profile_with(basis, hdr), overrides);
    crate::selection::CompatibilityTarget {
        width: effective.width_px,
        height: effective.height_px,
        hdr: effective.hdr,
    }
}

/// `compatibility_target_from`, with the HDR state asked of the system.
async fn compatibility_target(
    app: &tauri::AppHandle,
    screen: &PlayScreen,
    screens: &display::Screens,
    overrides: display::DisplayOverrides,
) -> crate::selection::CompatibilityTarget {
    compatibility_target_from(screen, screens, overrides, async |basis| display::hdr_of(app, basis).await).await
}

fn playback_source_choices(
    candidates: &[crate::selection::PlaybackCandidate],
    versions: &[PlaybackVersion],
) -> Vec<PlaybackSourceChoiceDto> {
    let mut source_ids = candidates
        .iter()
        .map(|candidate| candidate.source_id.clone())
        .collect::<Vec<_>>();
    source_ids.sort();
    source_ids.dedup();
    let mut choices = Vec::with_capacity(source_ids.len());
    for source_id in source_ids {
        let mut source_candidates = candidates
            .iter()
            .filter(|candidate| candidate.source_id == source_id)
            .cloned()
            .collect::<Vec<_>>();
        crate::selection::rank_candidates(
            &mut source_candidates,
            crate::selection::PlaybackSourcePolicy::Best,
            None,
        );
        let Some(best) = source_candidates.first() else {
            continue;
        };
        let source_name = versions
            .iter()
            .find(|version| version.source_id == source_id)
            .map(|version| version.source_name.clone())
            .unwrap_or_else(|| source_id.clone());
        let locality = match best.locality {
            crate::locality::EndpointLocality::SameMachine => "same-machine",
            crate::locality::EndpointLocality::Lan => "lan",
            crate::locality::EndpointLocality::Internet => "internet",
        };
        let resolution = if best.width > 0 && best.height > 0 {
            format!("{}×{}", best.width, best.height)
        } else {
            "Unknown resolution".to_string()
        };
        choices.push(PlaybackSourceChoiceDto {
            source_id,
            source_name,
            locality: locality.to_string(),
            quality_label: if best.hdr {
                format!("{resolution} · HDR")
            } else {
                format!("{resolution} · SDR")
            },
        });
    }
    choices.sort_by(|left, right| {
        left.source_name
            .to_lowercase()
            .cmp(&right.source_name.to_lowercase())
            .then_with(|| left.source_id.cmp(&right.source_id))
    });
    choices
}

fn ask_source_decision(
    candidates: &[crate::selection::PlaybackCandidate],
    affinity_source_id: Option<&str>,
) -> AskSourceDecision {
    let mut source_ids = candidates
        .iter()
        .map(|candidate| candidate.source_id.as_str())
        .collect::<Vec<_>>();
    source_ids.sort_unstable();
    source_ids.dedup();
    if let Some(affinity) = affinity_source_id.filter(|affinity| source_ids.contains(affinity)) {
        return AskSourceDecision::UseSource(affinity.to_string());
    }
    match source_ids.as_slice() {
        [] => AskSourceDecision::NoCandidate,
        [source_id] => AskSourceDecision::UseSource((*source_id).to_string()),
        [_, _, ..] => AskSourceDecision::Prompt,
    }
}

fn next_playback_affinity(
    ask_mode: bool,
    run_kind: Option<PlaybackRunKind>,
    explicit_source_id: Option<&str>,
    prior_affinity: Option<&str>,
    selected_source_id: &str,
) -> Option<String> {
    (ask_mode
        && run_kind.is_some()
        && (explicit_source_id.is_some() || prior_affinity.is_some()))
    .then(|| selected_source_id.to_string())
}

async fn select_playback_version(
    state: &AppState,
    item: &ItemDto,
    replace_session: Option<&str>,
    explicit_source_id: Option<&str>,
    affinity_source_id: Option<&str>,
    server_owned: bool,
    player: Option<crate::player::PlayerKind>,
) -> Result<PlaybackSelectionOutcome, PlayFailure> {
    const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

    let cfg = config::load_config().map_err(|_| {
        PlayFailure::fatal("couldn't read the saved playback preferences".to_string())
    })?;
    // Which player the play asks for: `player` when it is an automatic
    // relaunch, which stays in the player it replaces, otherwise the user's
    // setting. Read here, from the settings this choice is made with,
    // because a Compatible choice is made for the screen that player shows
    // the play on (review finding pw-2). This is before anything is resolved
    // or installed, so a settings file that cannot be read fails the play
    // while there is still nothing to undo (review finding sel-1).
    let wanted_player =
        player.unwrap_or_else(|| crate::player::PlayerKind::from_setting(cfg.player.as_deref()));
    // Which player the play will really run in (decisions D1 and D3 of
    // `.agents/plans/embedded-player.md`): what is asked for, and mpv's own
    // window whenever the embedded player cannot run. Decided here, once,
    // and carried to the launch, because the screen a Compatible copy is
    // ranked for is the screen of the player that runs the play, not of the
    // one asked for (review finding pw-2). Whether the embedded player can
    // run is asked only for a play that wants it (the answer comes from the
    // window). A play that can run embedded now and then cannot start there
    // after all still falls back at the start (`EmbeddedFallback`), and its
    // mpv window then opens on the play's screen: for a Compatible choice the
    // one decided below, which its copy was ranked for (review finding pw-2).
    let embedded_available = match wanted_player {
        crate::player::PlayerKind::External => Ok(()),
        crate::player::PlayerKind::Embedded => {
            crate::player::embedded_availability(&state.embedded, state.app_handle.get()).await
        }
    };
    let upcoming_player = crate::player::choose(wanted_player, &embedded_available);
    let policy = crate::selection::PlaybackSourcePolicy::from_config(
        cfg.playback_source_policy.as_deref(),
    )
    .map_err(PlayFailure::fatal)?;
    let override_source = if explicit_source_id.is_none()
        && policy != crate::selection::PlaybackSourcePolicy::Ask
    {
        saved_source(item, &cfg.merged_overrides)
            .map_err(|message| PlayFailure::unavailable(message.to_string()))?
    } else {
        None
    };
    let preferred_source = explicit_source_id.or(override_source);
    let mut backings = if server_owned {
        vec![crate::source::backing_ref_of(item)]
    } else {
        playback_backings(item)
    };
    if let Some(source_id) = preferred_source {
        backings.retain(|backing| backing.source_id == source_id);
        if backings.is_empty() {
            let source_name = state
                .registry
                .lock()
                .await
                .get(source_id)
                .map(|source| source.name())
                .unwrap_or_else(|| source_id.to_string());
            return Err(PlayFailure::unavailable(format!(
                "the preferred source “{source_name}” no longer has this title"
            )));
        }
    }

    let routed = {
        let registry = state.registry.lock().await;
        backings
            .into_iter()
            .filter_map(|backing| {
                registry
                    .route(&backing.rating_key)
                    .ok()
                    .map(|(source, raw)| (backing, source, raw))
            })
            .collect::<Vec<_>>()
    };
    if routed.is_empty() {
        return Err(PlayFailure::unavailable(
            "no configured source can play this title".to_string(),
        ));
    }

    let mut probes = tokio::task::JoinSet::new();
    for (backing, source, raw) in routed {
        probes.spawn(async move {
            let result = tokio::time::timeout(PROBE_TIMEOUT, source.playback_versions(&raw)).await;
            (backing, source, raw, result)
        });
    }

    let mut versions: Vec<PlaybackVersion> = Vec::new();
    let mut legacy = Vec::new();
    let mut probed_sources: HashMap<String, String> = HashMap::new();
    while let Some(joined) = probes.join_next().await {
        let Ok((backing, source, raw, result)) = joined else {
            continue;
        };
        match result {
            Ok(Ok(found)) if found.is_empty() => {
                legacy.push((backing, source, raw));
            }
            Ok(Ok(found)) => {
                probed_sources.insert(source.id(), raw);
                versions.extend(found);
            }
            Ok(Err(_)) | Err(_) => {}
        }
    }

    if versions.is_empty() {
        legacy.sort_by(|left, right| left.0.source_id.cmp(&right.0.source_id));
        let Some((backing, _source, raw)) = legacy.into_iter().next() else {
            let name = if let Some(source_id) = preferred_source {
                state
                    .registry
                    .lock()
                    .await
                    .get(source_id)
                    .map(|source| format!(" on “{}”", source.name()))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            return Err(PlayFailure::unavailable(format!(
                "no reachable playable copy was found{name}"
            )));
        };
        let mut selected_item = item.clone();
        selected_item.rating_key = backing.rating_key;
        selected_item.source_id = backing.source_id.clone();
        return Ok(PlaybackSelectionOutcome::Ready {
            selection: Box::new(PlaybackSelection {
            source_id: backing.source_id,
            raw_item_key: raw,
            version_id: None,
            item: selected_item,
            player: upcoming_player,
            screen: PlayDestination::DecidedAtLaunch,
            }),
            ask_mode: policy == crate::selection::PlaybackSourcePolicy::Ask,
        });
    }

    let mut locality_cache: HashMap<(String, bool), crate::locality::EndpointLocality> =
        HashMap::new();
    let mut candidates = Vec::with_capacity(versions.len());
    for version in &versions {
        let key = (
            version.endpoint.as_str().to_string(),
            version.provider_verified_local,
        );
        let locality = if let Some(locality) = locality_cache.get(&key) {
            *locality
        } else {
            let locality = crate::locality::classify_endpoint(
                &version.endpoint,
                version.provider_verified_local,
            )
            .await;
            locality_cache.insert(key, locality);
            locality
        };
        candidates.push(crate::selection::PlaybackCandidate {
            source_id: version.source_id.clone(),
            version_id: version.version_id.clone(),
            width: version.width,
            height: version.height,
            hdr: version.hdr,
            bitrate: version.bitrate,
            direct_play_rank: version.direct_play_rank,
            locality,
        });
    }
    if policy == crate::selection::PlaybackSourcePolicy::Ask && explicit_source_id.is_none() {
        match ask_source_decision(&candidates, affinity_source_id) {
            AskSourceDecision::UseSource(source_id) => {
                candidates.retain(|candidate| candidate.source_id == source_id);
            }
            AskSourceDecision::Prompt => {
                let choices = playback_source_choices(&candidates, &versions);
                return Ok(PlaybackSelectionOutcome::Choice(choices));
            }
            AskSourceDecision::NoCandidate => {}
        }
    }
    // Only a Compatible choice ranks for the screen the play is shown on, so
    // only it decides that screen here, once, before the copy is chosen; the
    // launch asks for it and for no other (review findings pw-1 and pw-2).
    // Decided after the probes, so that a player that has just ended has had
    // that long to report where its window was. Every other policy looks at
    // no screen here: its play's screen is decided at the launch, after the
    // stream is resolved (third review of pw-1, comment 5).
    let ranking = match state.app_handle.get() {
        Some(app) if policy == crate::selection::PlaybackSourcePolicy::Compatible => {
            let overrides = playback_display_overrides(&cfg).map_err(PlayFailure::fatal)?;
            let (_, saved_first_screen) =
                config::first_window_of_run(&cfg).map_err(PlayFailure::fatal)?;
            let (screen, screens) = decide_play_screen(
                state,
                replace_session,
                upcoming_player.kind,
                saved_first_screen.as_deref(),
            )
            .await;
            let target = compatibility_target(app, &screen, &screens, overrides).await;
            Ranking::ForScreen { screen, target }
        }
        _ => Ranking::ByPolicy(policy),
    };
    let (winner, destination) = rank_and_place(&mut candidates, ranking)
        .ok_or_else(|| PlayFailure::unavailable("no playable copy was found".to_string()))?;
    let selection = selection_for_winner(
        versions,
        &mut probed_sources,
        &winner,
        item,
        upcoming_player,
        destination,
    )?;
    Ok(PlaybackSelectionOutcome::Ready {
        selection: Box::new(selection),
        ask_mode: policy == crate::selection::PlaybackSourcePolicy::Ask,
    })
}

/// The selection a ranking's winner makes: the very version that won, by its
/// source AND its version id (a source may offer several copies of one
/// title), routed by the key its source was probed with. Kept apart so that
/// a test runs it from the ranking to the stream the play is resolved to
/// (`resolve_selected`; second review of finding pw-2).
fn selection_for_winner(
    versions: Vec<PlaybackVersion>,
    probed_sources: &mut HashMap<String, String>,
    winner: &crate::selection::PlaybackCandidate,
    item: &ItemDto,
    player: crate::player::PlayerChoice,
    screen: PlayDestination,
) -> Result<PlaybackSelection, PlayFailure> {
    let version = versions
        .into_iter()
        .find(|version| {
            version.source_id == winner.source_id && version.version_id == winner.version_id
        })
        .ok_or_else(|| PlayFailure::fatal("playback selection lost its source".to_string()))?;
    let raw_item_key = probed_sources
        .remove(&version.source_id)
        .ok_or_else(|| PlayFailure::fatal("playback selection lost its route".to_string()))?;
    let mut selected_item = item.clone();
    selected_item.rating_key = version.item_key;
    selected_item.source_id = version.source_id.clone();
    Ok(PlaybackSelection {
        source_id: version.source_id,
        raw_item_key,
        version_id: Some(version.version_id),
        item: selected_item,
        player,
        screen,
    })
}

/// The stream a selection plays: its version when it has one, otherwise the
/// source's own default copy.
async fn resolve_selected(
    src: &dyn crate::source::MediaSource,
    selection: &PlaybackSelection,
    include_markers: bool,
    quality: &str,
) -> Result<crate::source::StreamResolution, String> {
    match selection.version_id.as_deref() {
        Some(version_id) => {
            src.resolve_stream_version(
                &selection.raw_item_key,
                selection.item.duration_ms,
                version_id,
                include_markers,
                quality,
            )
            .await
        }
        None => {
            src.resolve_stream(
                &selection.raw_item_key,
                selection.item.duration_ms,
                include_markers,
                quality,
            )
            .await
        }
    }
}

struct PlayLaunchRequest<'a> {
    item: &'a ItemDto,
    start_from_beginning: bool,
    session_id: &'a str,
    playlist: Option<PlaylistLocation>,
    replace_session: Option<&'a str>,
    run_kind: Option<PlaybackRunKind>,
    explicit_source_id: Option<&'a str>,
    persist_explicit_choice: bool,
    /// A one-off quality chosen from the title's own menu. It applies to this
    /// play and is never written to config — the situation changes, not the
    /// title (`.agents/decisions.md`, 2026-07-25). `None` uses the setting.
    quality_override: Option<&'a str>,
    /// Start here exactly, ignoring both resume sources. Only an Automatic
    /// step-down sets it, to resume where the replaced player actually was.
    resume_override_ms: Option<u64>,
    /// A short OSD line explaining a play the user did not start.
    osd_notice: Option<String>,
    /// Steps this logical play has already taken (see `PlaySpec::steps_taken`).
    steps_taken: u32,
    /// This launch continues a play Automatic is already managing.
    ///
    /// Carried explicitly because a step-down relaunches at a CONCRETE tier:
    /// inferring "is this Automatic?" from the resolved quality made every
    /// replacement unwatched, so Automatic could take exactly one step and the
    /// cap, the cooldown and the step count were all unreachable (finding
    /// `or-1`, codex openreview 2026-07-26).
    continues_automatic: bool,
    /// The player this launch must use because it replaces a running play: a
    /// replacement stays in the player it replaces. `None` chooses from the
    /// user's setting, which is every play the user starts.
    player: Option<crate::player::PlayerKind>,
}

/// Whether Automatic manages this launch, and therefore whether it is watched.
///
/// `resolved` is the quality this play will actually use, after any one-off from
/// the title's menu has been applied. A play that resolved to Automatic is
/// managed; one that resolved to a concrete tier is not, which is exactly what
/// makes a deliberate menu choice a choice rather than a request to adapt. A
/// relaunch Automatic itself started stays managed whatever tier it resolved to
/// — the case `or-1` got wrong, and the only reason this takes a flag at all.
///
/// It deliberately does NOT also test "was there a one-off?". That clause was
/// unguardable: a one-off resolves to its own tier, so `resolved` already
/// carries the distinction, and the only input it changed was a one-off of
/// `automatic` itself — which a user asking for Automatic should get.
fn automatic_manages(continues_automatic: bool, resolved: &str) -> bool {
    continues_automatic || resolved == config::PLAYBACK_QUALITY_AUTOMATIC
}

fn playback_certificate_checked(certificate_check_on: bool, url: &str) -> bool {
    certificate_check_on && url.starts_with("https://")
}

async fn play_by_key(
    state: &AppState,
    request: PlayLaunchRequest<'_>,
) -> Result<PlayCommandResult, PlayFailure> {
    // Serialize the whole resolve+stop-old+spawn sequence so overlapping triggers
    // can't both spawn an mpv and lose one of the child handles.
    let _play = state.play_lock.lock().await;
    play_by_key_locked(state, request).await
}

async fn play_by_key_locked(
    state: &AppState,
    request: PlayLaunchRequest<'_>,
) -> Result<PlayCommandResult, PlayFailure> {
    let PlayLaunchRequest {
        item,
        start_from_beginning,
        session_id,
        playlist,
        replace_session,
        run_kind,
        explicit_source_id,
        persist_explicit_choice,
        quality_override,
        resume_override_ms,
        osd_notice,
        steps_taken,
        continues_automatic,
        player,
    } = request;
    if !validate_playback_session(state, replace_session).await {
        return Err(PlayFailure::superseded());
    }
    if replace_session.is_none() {
        state.playback_choices.lock().await.clear();
    }
    let prior_affinity = if let (Some(expected), Some(kind)) = (replace_session, run_kind) {
        state
            .playback_run
            .lock()
            .await
            .as_ref()
            .filter(|run| run.session_id == expected && run.kind == kind)
            .and_then(|run| run.affinity_source_id.clone())
    } else {
        None
    };
    let server_owned = run_kind == Some(PlaybackRunKind::ServerPlaylist);
    let selection = select_playback_version(
        state,
        item,
        replace_session,
        explicit_source_id,
        prior_affinity.as_deref(),
        server_owned,
        player,
    )
    .await?;
    let (selection, ask_mode) = match selection {
        PlaybackSelectionOutcome::Ready {
            selection,
            ask_mode,
        } => (*selection, ask_mode),
        PlaybackSelectionOutcome::Choice(choices) => {
            let request = PlaybackSourceChoiceRequestDto {
                request_id: uuid::Uuid::new_v4().to_string(),
                title: item.title.clone(),
                choices,
            };
            state.playback_choices.lock().await.insert_at(
                PendingPlaybackChoice {
                    request: request.clone(),
                    created_at: Instant::now(),
                    item: item.clone(),
                    start_from_beginning,
                    session_id: session_id.to_string(),
                    playlist,
                    replace_session: replace_session.map(str::to_string),
                    run_waiting: replace_session.is_some(),
                    run_kind,
                },
                Instant::now(),
            );
            return Ok(PlayCommandResult::SourceChoiceRequired { request });
        }
    };
    if persist_explicit_choice && !ask_mode {
        if let Some(source_id) = explicit_source_id.filter(|_| item.canonical_id.is_some()) {
            let keys = override_keys(item);
            let source_id = source_id.to_string();
            config::update(move |cfg| {
                update_saved_source(&mut cfg.merged_overrides, keys, Some(&source_id));
                Ok(())
            })
            .map_err(PlayFailure::fatal)?;
        }
    }
    let next_affinity = next_playback_affinity(
        ask_mode,
        run_kind,
        explicit_source_id,
        prior_affinity.as_deref(),
        &selection.source_id,
    );
    let src = state
        .registry
        .lock()
        .await
        .get(&selection.source_id)
        .ok_or_else(|| PlayFailure::unavailable("the selected source was removed".to_string()))?;
    let item = &selection.item;
    // Resolve the skip policies before stream resolution: with every kind Off
    // the server is never asked for markers at all.
    let skip_policies = SkipPolicies::load()?;
    let include_markers = skip_policies.any_enabled();
    // Which player runs this play: what it asks for (the one it replaces when
    // it is an automatic relaunch, otherwise the user's setting), and mpv's
    // own window whenever the embedded player cannot run. Decided once, by
    // the choice of copy above, before anything is resolved or installed: a
    // settings file that cannot be read then fails the play while there is
    // still nothing to undo. Past the point where the session is installed,
    // the only way out is the launch-failure path at the end of this
    // function, which undoes it (review finding sel-1). The copy was chosen
    // for the screen this player shows the play on (review finding pw-2).
    let player_choice = selection.player.clone();
    // How this play's window opens if it is the first external play of this
    // run, and on which screen: the player window setting. Read here for the
    // same reason as the player above; used only when this run has no window
    // of its own yet. The screen is used only when the launch decides it
    // (`screen_at_launch`); a Compatible copy's was decided with the copy.
    let (first_of_run, saved_first_screen) = config::load_config()
        .map_err(|_| "could not read Vela settings".to_string())
        .and_then(|cfg| config::first_window_of_run(&cfg))
        .map_err(PlayFailure::fatal)?;
    // Whether the player is told to check the server's certificate
    // (`mpv_tls_verify`; plan tls-verify). Read like the settings above: a
    // settings file that cannot be read fails the play, it is never guessed.
    let certificate_check_on = config::load_config()
        .map_err(|_| "could not read Vela settings".to_string())
        .map(|cfg| cfg.mpv_tls_verify != Some(false))
        .map_err(PlayFailure::fatal)?;
    // The quality for this play, resolved once here so the sources never read
    // config themselves. A one-off menu choice wins for this launch only; it is
    // validated against the same closed set the setting uses, so a value the
    // frontend invented can never reach a source, and it is NEVER persisted.
    let quality = match quality_override.filter(|value| config::is_playback_quality(value)) {
        Some(chosen) => chosen.to_string(),
        None => config::load_config()
            .map(|cfg| config::playback_quality(cfg.playback_quality.as_deref()))
            .unwrap_or_else(|_| config::PLAYBACK_QUALITY_ORIGINAL.to_string()),
    };
    let resolved = resolve_selected(src.as_ref(), &selection, include_markers, &quality)
        .await
        .map_err(PlayFailure::unavailable)?;

    // Resolve first so a just-ended process can deliver its final IPC events
    // while a slow server prepares this play. Every play, manual or automatic,
    // opens its window the way the last external play that started left it;
    // until there is one in this run, as the player window setting says.
    let inherited_window_state = {
        let current = state
            .playback_window_session
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        opening_window(&current, first_of_run)
    };
    // The screen: a Compatible copy's was decided with the copy, before the
    // stream was resolved, and is not looked at again, neither where Vela's
    // window is now nor what the record says now (review finding pw-1);
    // whichever player runs the play is asked for it, also mpv's own window
    // when the embedded player cannot start the play after all (review
    // finding pw-2). Any other play's screen is decided now, once the stream
    // is resolved, like the window state above (the plan's Slice 1; third
    // review of pw-1, comment 5), as for a play in mpv's own window: the
    // only player that uses it, also for a play the embedded player cannot
    // start.
    let screen = screen_at_launch(selection.screen, async || {
        decide_play_screen(
            state,
            replace_session,
            crate::player::PlayerKind::External,
            saved_first_screen.as_deref(),
        )
        .await
        .0
    })
    .await;
    // How Vela opens this window stands until mpv reports otherwise, even
    // when the reader never connects (pw-9). The requested screen is not a
    // measurement of where the compositor actually placed the window.
    let window_observation =
        playback::WindowStateObservation::opened_at(inherited_window_state);

    // Grab the teardown handle before `resolved` is consumed below. Whatever
    // started a transcode is obliged to stop it: neither server has a
    // keep-alive, and how an abandoned session expires is unknown.
    let transcode_session = resolved.transcode_session.clone();
    // The tracker can observe a very fast mpv exit before this async command
    // resumes from spawn_blocking. Hold its final recents stamp until the
    // post-launch record attempt has completed, or finish() could run first
    // and leave a permanently unstamped open entry behind.
    let recents_ready = std::sync::Arc::new(PlayStartGate::default());
    let playback_started_at_ms = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let _release_recents_on_return = OpenPlayStartGateOnDrop(recents_ready.clone());

    // What starting the play consists of, once its session is installed:
    // stop the previous player, register a transcode, start the player.
    // WRITTEN here, RUN below. It is a block of its own, built before the
    // installation and awaited right after it, for one reason: ONE place
    // undoes the installation when the play does not start (the `Err` arm
    // below), and a failure must not be able to leave this function between
    // the two. Inside this block a `?` or a `return` leaves the block, with
    // a message that arm receives. Between the installation and the arm
    // there is then a single line, which cannot fail (review finding sel-1).
    let launch = async {
        // Cancel the prior tracker and terminate the prior mpv so we never run two
        // players. The kill is a non-blocking syscall; the reap is handed to the
        // periodic reaper via reap_queue.
        if let Some(prev) = state
            .tracking_stop
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            prev.store(true, Ordering::Relaxed);
        }
        let prev_child = state
            .current_child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let mut prior_include_error = None;
        if let Some(mut child) = prev_child {
            if let Err(error) = child.remove_consumed_header_include() {
                prior_include_error = Some(error);
            }
            let _ = child.kill();
            state
                .reap_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(child);
        }

        // Sources that keep no server-side progress (the local family) resolve
        // resume_ms 0 — fall back to Vela's own stamped position so a Continue
        // Watching click actually continues (2026-07-04 hero decision). A server
        // that supplies a position still wins: it is the watch-state authority.
        let local_resume_ms = if !start_from_beginning && resolved.resume_ms == 0 {
            let cfg = config::load_config()
                .map_err(|_| "could not read Vela settings".to_string())?;
            crate::recents::resume_stamp_ms(&cfg, &item.rating_key)
        } else {
            0
        };
        // An Automatic step-down resumes at the position the replaced player had
        // actually reached — the server's stamp lags it by up to a report interval,
        // and resuming even a few seconds back is a visible stutter in what should
        // look like the picture quality changing.
        let resume_ms = match resume_override_ms {
            Some(exact) => exact,
            None => playback_start_ms(start_from_beginning, resolved.resume_ms, local_resume_ms),
        };
        // Resolve the bundled mpv autocrop script here (the command layer holds the
        // AppHandle; `playback::play` does not). Whether it's injected depends on the
        // `mpv_autocrop` config mode, decided when the launch is described
        // (`player::launch::build_launch`). `resolve` only computes the
        // path; `play` existence-checks before use.
        let resolve_resource = |name: &str| {
            state.app_handle.get().and_then(|app| {
                use tauri::Manager;
                app.path()
                    .resolve(
                        format!("mpv-scripts/{name}"),
                        tauri::path::BaseDirectory::Resource,
                    )
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned())
            })
        };
        let autocrop_script = resolve_resource("autocrop.lua");
        // Vela's trigger shim rides next to the stock script (auto mode disables
        // the stock trigger and lets the shim fire detection after a settle
        // delay — the stock trigger breaks on --start resumes; see the shim).
        let autocrop_shim = resolve_resource("vela-autocrop.lua");
        // Vela's own crop script, the only one a play in Vela's own window
        // loads (same mode, same existence check when the launch is described).
        let crop_script = resolve_resource("vela-crop.lua");
        // Own the session in app state from here on. The end callback alone is not
        // enough: app exit kills mpv and returns without waiting for any tracker
        // tail, so a teardown that only exists inside that callback — or in a task
        // detached from it — can be lost with the runtime and leave an encoder
        // running on the user's server (finding `tr-4`). Registering here also
        // covers the launch-failure path below, which never reaches the callback.
        if let Some(session) = transcode_session.clone() {
            if let Some(replaced) = register_active_transcode(&state.active_transcode, &src, session) {
                // A play that supersedes another must stop the encoder it
                // supersedes; the old tracker's tail can no longer claim it.
                stop_transcode_record(replaced).await;
            }
        }
        let markers_script = resolve_resource("vela-markers.lua");
        // Keep only the kinds the user actually enabled: the script must never be
        // handed a range it is not allowed to act on.
        let markers: Vec<crate::source::MediaMarker> = resolved
            .markers
            .into_iter()
            .filter(|marker| !skip_policy_for(marker.kind, &skip_policies).is_off())
            .collect();
        // The player chosen above runs this play (decisions D1 and D3 of
        // `.agents/plans/embedded-player.md`). A fallback never fails the
        // play; it is explained once, in one line, on the player that did
        // start.
        *state.active_playback_player.lock().await = Some((session_id.to_string(), player_choice.kind));
        // What this play does about explaining a fallback: once per run of Vela,
        // and never from an automatic relaunch (`player::FallbackNotices::plan`).
        let notice_plan = state
            .embedded_fallback_notices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .plan(player.is_none(), player_choice.fallback.as_ref());
        // A notice the launch already carries wins; the explanation then stays
        // due for a later play.
        if let Some(reason) = &notice_plan.explain {
            // Once per reason, like the line on screen: the on-screen line is
            // short and gone in two seconds, and this is where to look later.
            eprintln!(
                "vela: playing in the external player: {}",
                reason.notice()
            );
        }
        let explained = notice_plan.explain.filter(|_| osd_notice.is_none());
        let fallback_notice = explained.as_ref().map(|reason| reason.notice());
        // The user has been told only once the line has really reached the
        // player. It is sent a moment after the player starts, and a play that is
        // replaced before then never shows it: that explanation stays due.
        let told_when_shown = |reason: crate::player::EmbeddedUnavailable| {
            let notices = state.embedded_fallback_notices.clone();
            std::sync::Arc::new(move || {
                notices
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .explained(&reason);
            }) as playback::NoticeShown
        };
        let on_notice_shown = explained.map(told_when_shown);
        // D3, the last case: the embedded player could run when asked, a
        // moment ago, and cannot start this play after all. `playback::play`
        // then starts the play in the external player, and this is what the
        // play says about it: the same one line, under the same once-per-run
        // rule, as for a play that was given the external player to begin
        // with.
        let if_embedded_cannot_start = match player_choice.kind {
            crate::player::PlayerKind::External => playback::EmbeddedFallback::default(),
            crate::player::PlayerKind::Embedded => {
                let explain = state
                    .embedded_fallback_notices
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .plan(
                        player.is_none(),
                        Some(&crate::player::EmbeddedUnavailable::StartFailed),
                    )
                    .explain;
                playback::EmbeddedFallback {
                    notice: explain.as_ref().map(|reason| reason.notice()),
                    on_notice_shown: explain.map(told_when_shown),
                }
            }
        };
        // Whether the player checks a certificate for this play: an `https`
        // stream with the check on (`mpv_tls_verify`). Only then is a play
        // that ended before it was seen to start reported as one whose
        // certificate may have been refused; any other early end is
        // reported as it always was.
        let certificate_checked = playback_certificate_checked(certificate_check_on, &resolved.url);
        let spec = playback::PlaySpec {
            player: player_choice.kind,
            url: resolved.url,
            title: item.title.clone(),
            http_headers: resolved.http_headers,
            start_seconds: resume_ms as f64 / 1000.0,
            autocrop_script,
            autocrop_shim,
            crop_script,
            inherited_window_state,
            screen_name: screen.name,
            screen_source: screen.source,
            window_observation: window_observation.clone(),
            screens: display::screens_for_mpv(state.app_handle.get()).await,
            markers_script,
            markers,
            intro_policy: skip_policies.intro,
            credits_policy: skip_policies.credits,
            commercial_policy: skip_policies.commercial,
            // Automatic only. Whether a lower tier actually exists is NOT checked
            // here: that needs a decision round trip per play, and a verdict is
            // rare — `apply_step_down` resolves the ladder when one actually
            // arrives, and declines if there is nowhere to go.
            step_down: automatic_manages(continues_automatic, &quality).then(|| {
                let queue = state.step_down.clone();
                let session = session_id.to_string();
                let already = steps_taken;
                let running_quality = quality.clone();
                std::sync::Arc::new(move |position_ms: u64, reason| {
                    queue.request(StepDownRequest {
                        session_id: session.clone(),
                        position_ms,
                        reason,
                        steps_taken: already,
                        current_quality: running_quality.clone(),
                    });
                }) as playback::StepDownNotify
            }),
            duration: item.duration_ms.map(Duration::from_millis),
            osd_notice: osd_notice.or(fallback_notice),
            on_notice_shown,
            if_embedded_cannot_start,
            steps_taken,
        };
        // A tracker tail publishes a refresh after its final sampled server
        // check-in for quits/errors. For clean EOF the dispatcher publishes that
        // first refresh after local admission, then a second, authoritative one
        // after the servers' played-state writes and any successor start.
        // This first one also names its session and says whether the run is
        // over (`end_is_run_over`): an end that is not clean reaches no
        // dispatcher, and the page leaves the run's fullscreen on it.
        // Payloads carry ids and flags only — never URLs or tokens.
        let on_end: Option<playback::EndNotify> = {
            use tauri::Emitter;
            let latest_window = state.playback_window_session.clone();
            let app = state.app_handle.get().cloned();
            let source_id = src.id().to_string();
            let item_key = item.rating_key.clone();
            let watch_key = item.watch_key.clone();
            let watch_backings = watched_state_backings(item);
            let media_type = item.media_type.clone();
            let session_id = session_id.to_string();
            let recents_ready = recents_ready.clone();
            let playback_started_at_ms = playback_started_at_ms.clone();
            let advance = state.playback_advance.clone();
            let transcode_slot = state.active_transcode.clone();
            let transcode_session = transcode_session.clone();
            Some(std::sync::Arc::new(move |end: playback::PlaybackEnd| {
                let position_ms = end.position_ms;
                // Stop the server-side transcode first: it costs the user's server
                // real work, and the recents/event bookkeeping below must not be
                // able to skip it by returning early. This runs on the tracker's
                // own thread, outside any runtime, so it BLOCKS until the DELETE
                // lands or its deadline expires rather than detaching a task the
                // process may outlive.
                if let Some(session) = transcode_session.as_deref() {
                    if let Some(record) = take_active_transcode(&transcode_slot, session) {
                        stop_transcode_record_blocking(record);
                    }
                }
                if !recents_ready.wait_succeeded() {
                    return;
                }
                // Stamp Vela's recents BEFORE emitting, so the refresh the event
                // triggers reads the updated list. Runs on the tracker thread —
                // synchronous config I/O is fine there.
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let key = item_key.clone();
                let finishing_session = session_id.clone();
                // How the play left its window, kept for the next run of Vela
                // in the same write as the recents stamp: at the end of a play
                // and never on a timer. What the window-state reader has
                // applied by now depends on how the play ended:
                // - The play ended by itself (mpv quit or reached its end):
                //   the tracker's tail or the end watcher got here on the
                //   reader's `done`, which the reader sets only after it read
                //   mpv's connection to its end. This is all the play reported.
                // - mpv ended before the reader had connected: the reader gave
                //   up and set `done`; the opening flags and size are handed
                //   on, and the settings keep what they had for unknown
                //   fields, including the unobserved screen (pw-9).
                // - The play was cancelled by a newer play: the tail and the
                //   end watcher got here on the stop flag, which does not wait
                //   for the reader. The reader may still be running, with
                //   lines unread; it applies at most the line it is reading
                //   and stops at the next. A change it applies after this
                //   write is saved only by a later write: Vela's exit (which
                //   waits for this reader while this is still the last
                //   external play, review finding pw-8), or, when the newer
                //   play runs in mpv's own window, that play's end or Vela's
                //   exit, which save the newer play's window instead. A change
                //   it never reads is lost, and when no play in mpv's own
                //   window follows (the newer one is embedded, or fails to
                //   start) the window saved here stays saved after Vela exits.
                // - Vela is quitting: the exit kills mpv, hands the window
                //   over (waiting for this reader) and only then sets the stop
                //   flag, so a connected reader reaches the end of the killed
                //   mpv's connection first, as in the first case.
                // The start gate above has opened, so a play that started has
                // been published. Whether it is still the last external play
                // is decided inside the write.
                let _ = write_play_end(
                    |change| config::update(change),
                    &latest_window,
                    &session_id,
                    move |cfg| {
                        crate::recents::finish_session(cfg, &key, &finishing_session, position_ms, now_ms);
                    },
                );
                // A proven clean EOF gets its first refresh from the dispatcher,
                // after local admission. Publishing it here would let Home read
                // recents/tombstones before that admission. Without an EOF yet,
                // report here without waiting for the watcher. If EOF arrives
                // later, this report precedes admission, as before 2ab8ac5; the
                // completion carries that fact so the dispatcher won't repeat it.
                let clean_eof = advance.saw_eof(&session_id);
                let first_report_sent = if let Some(app) = app.as_ref().filter(|_| !clean_eof) {
                    use tauri::Manager;
                    // A plain thread outside any runtime: the active
                    // session's lock is waited for here, and held only to
                    // read it.
                    let run_over = tracker_end_is_run_over(
                        &app.state::<AppState>(),
                        clean_eof,
                        &session_id,
                    );
                    let _ = app.emit(
                        "playback-ended",
                        serde_json::json!({
                            "sourceId": source_id,
                            "itemKey": item_key.clone(),
                            "sessionId": session_id.clone(),
                            "runOver": run_over,
                            "failedToStart": run_over && end.failed_to_start && certificate_checked,
                        }),
                    );
                    true
                } else {
                    false
                };
                advance.mark_ended(PlaybackCompletion {
                    session_id: session_id.clone(),
                    item_key: item_key.clone(),
                    first_report_sent,
                    watch_key: watch_key.clone(),
                    started_at_ms: playback_started_at_ms.load(Ordering::SeqCst),
                    watch_backings: watch_backings.clone(),
                    media_type: media_type.clone(),
                }, |report| {
                    if let Some(app) = app.as_ref() {
                        let _ = app.emit("playback-ended", report);
                    }
                });
            }) as playback::EndNotify)
        };
        let progress = resolved.progress;
        let child_slot = state.current_child.clone();
        let shutting_down = state.shutting_down.clone();
        let advance = state.playback_advance.clone();
        let playback_session = session_id.to_string();
        let embedded_launcher =
            crate::player::embedded_launcher(&state.embedded, state.app_handle.get());
        // The player view's state; `play` hands it to an embedded play only.
        let on_state = state.app_handle.get().cloned().map(|app| {
            std::sync::Arc::new(move |player_state: &crate::player::report::PlayerState| {
                let _ = tauri::Emitter::emit(&app, crate::player::report::EVENT, player_state);
            }) as crate::player::report::StateNotify
        });
        let played = if let Some(error) = prior_include_error {
            Err(error)
        } else {
            tauri::async_runtime::spawn_blocking(move || {
                playback::play(
                    &spec,
                    progress,
                    playback::Players {
                        slot: &child_slot,
                        shutting_down: &shutting_down,
                        embedded: embedded_launcher.as_deref(),
                    },
                    &advance,
                    playback_session,
                    on_end,
                    on_state,
                )
            })
            .await
            .map_err(|e| format!("playback task failed: {e}"))
            .and_then(|r| r)
        };
        // Which player is running the play. Not always the one chosen: see
        // `if_embedded_cannot_start` above. What is recorded about the play
        // follows the player that started.
        let fell_back = played
            .as_ref()
            .is_ok_and(|started| started.player != player_choice.kind);
        if fell_back {
            *state.active_playback_player.lock().await =
                Some((session_id.to_string(), crate::player::PlayerKind::External));
        }
        let played = played.map(|started| started.stop);
        let started_player = if fell_back {
            crate::player::PlayerKind::External
        } else {
            player_choice.kind
        };
        let recent = item.clone();
        let recent_session = session_id.to_string();
        let completion_started_at_ms = playback_started_at_ms.clone();
        let launched_window_session = PlaybackWindowSession {
            session_id: session_id.to_string(),
            player: started_player,
            observation: window_observation,
        };
        let window_slot = &state.playback_window_session;
        let played = publish_started_play(played, window_slot, launched_window_session, || {
            // Only a play that started, in the player it was given, has shown
            // that there is nothing to fall back from. (An explanation is
            // recorded when it is shown, above.)
            if notice_plan.forget_when_started && !fell_back {
                state
                    .embedded_fallback_notices
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .forget();
            }
            let started_at_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0);
            completion_started_at_ms.store(started_at_ms, Ordering::SeqCst);
            if let Err(e) = config::update(move |cfg| {
                crate::recents::record_play_start(
                    cfg,
                    recent,
                    start_from_beginning,
                    recent_session,
                    started_at_ms,
                );
                Ok(())
            }) {
                eprintln!("vela: couldn't record started playback: {e}");
            }
        });
        played
    };

    // A failed resolve leaves the currently-playing context intact. Only once
    // the replacement has a real stream do we provisionally install its
    // context (`install_and_launch`). The play lock keeps the expected session
    // valid between the check above and this installation.
    let cursor = playlist.map(|location| PlaylistCursor {
        owner: location.owner,
        playlist_id: location.playlist_id,
        entry_id: location.entry_id,
        index: location.index,
        session_id: session_id.to_string(),
    });
    let stop = install_and_launch(
        state,
        PlayInstall {
            session_id,
            item,
            run_kind,
            affinity_source_id: next_affinity,
            cursor,
            transcode_session: transcode_session.as_deref(),
        },
        launch,
        |end| report_playback_ended(state, end),
    )
    .await
    .map_err(PlayFailure::launch_failed)?;
    *state
        .tracking_stop
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(stop);
    recents_ready.succeed();
    Ok(PlayCommandResult::Started {
        session_id: session_id.to_string(),
    })
}

/// The page says where it has put the video, in CSS pixels relative to the
/// page. Kept even when nothing is playing: the next embedded play starts
/// there. Not `async` on purpose, so that it runs on the window's own thread,
/// the only one that may move the video surface.
#[tauri::command]
pub fn player_set_rect(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        // `as` saturates and turns a NaN into 0; the host cuts the result to
        // the page.
        let reported = crate::player::embedded::Rect {
            x: x.round() as i32,
            y: y.round() as i32,
            width: width.round() as i32,
            height: height.round() as i32,
        };
        let slot = state
            .current_child
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let session = match slot.as_ref() {
            Some(crate::player::PlayerHandle::Embedded(session)) => Some(session),
            _ => None,
        };
        state.embedded.place(&app, reported, session);
    }
    // Windows mpv 0.42's w32_common.c installs a parent window hook and
    // fits the disabled child to the entire client area. There is no separate
    // placement operation: the page currently covers that whole area.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (x, y, width, height, app, state);
    }
}

/// The page has loaded. In embedded window mode this is the proof that the
/// window came up well enough for the user to reach Settings (see
/// `player::embedded::startup`); otherwise it means nothing.
#[tauri::command]
pub fn player_window_ready() {
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    crate::player::embedded::startup::window_came_up();
}

/// The player view's controls: one of ten commands to the embedded play the
/// view belongs to (`crate::player::control`). A view left over from an
/// earlier play reaches nothing, and an external player is never driven or
/// stopped from here. The arguments are plain JSON so that every refusal is
/// one of Vela's own fixed texts. All of it runs on the blocking pool: it
/// takes the player slot's lock and may wait on mpv's socket.
#[tauri::command]
pub async fn player_command(
    session_id: serde_json::Value,
    name: serde_json::Value,
    args: serde_json::Value,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let slot = state.current_child.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::player::control::command(&slot, &session_id, &name, &args)
    })
    .await
    .unwrap_or_else(|_| Err(crate::player::control::NOT_RUNNING.to_string()))
}

/// The player view's fullscreen: on only for the running embedded play, off
/// always. What the window really did arrives as `window-fullscreen`
/// (`player::embedded::follow_fullscreen`); Tauri's own answer is only the
/// last request. Whose play it is, is asked under the slot's lock, and the
/// page's claim on fullscreen is recorded under that same lock
/// (`AppState::player_fullscreen_held`, read by a launch that failed, review
/// finding pc-2); the window is asked after that lock is let go of, from the
/// blocking pool.
///
/// Answers whether the page holds the player's fullscreen once the request is
/// dealt with: a refused "on" leaves the claim as it was. The page takes its
/// own claim from this answer, so that its claim and this copy agree, and
/// sends its requests one at a time (`fullscreenRequests` in
/// `src/lib/playerControls.ts`), each after the last one's answer, so the
/// window is asked in the order the page asked (review finding pc-2).
#[tauri::command]
pub async fn player_fullscreen(
    session_id: serde_json::Value,
    on: serde_json::Value,
    app: tauri::AppHandle,
) -> bool {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let on = on.as_bool() == Some(true);
        let state = app.state::<AppState>();
        let claim = claim_player_fullscreen(&state, &session_id, on);
        if claim.ask_window {
            if let Some(window) = app.webview_windows().into_values().next() {
                let _ = window.set_fullscreen(on);
            }
        }
        claim.held
    })
    .await
    .unwrap_or(false)
}

/// What `player_fullscreen` does with one request.
#[derive(Debug, PartialEq, Eq)]
struct FullscreenClaim {
    /// Whether the window is to be asked.
    ask_window: bool,
    /// Whether the page holds the player's fullscreen after the request.
    held: bool,
}

/// The page's claim on the player's fullscreen, as `player_fullscreen` keeps
/// it: on only for the running embedded play of `session_id`, recorded with
/// the slot's lock held; off always. A refused "on" changes nothing.
fn claim_player_fullscreen(
    state: &AppState,
    session_id: &serde_json::Value,
    on: bool,
) -> FullscreenClaim {
    if !on {
        state.player_fullscreen_held.store(false, Ordering::SeqCst);
        return FullscreenClaim {
            ask_window: true,
            held: false,
        };
    }
    let mut slot = state.current_child.lock().unwrap_or_else(|e| e.into_inner());
    if !crate::player::control::is_running_embedded_play(&mut slot, session_id) {
        return FullscreenClaim {
            ask_window: false,
            held: state.player_fullscreen_held.load(Ordering::SeqCst),
        };
    }
    state.player_fullscreen_held.store(true, Ordering::SeqCst);
    FullscreenClaim {
        ask_window: true,
        held: true,
    }
}

/// Play one item, either resuming its resolved position or explicitly starting
/// from the beginning. A single item has no persistent sequence context.
#[tauri::command]
pub async fn play_item(
    item: ItemDto,
    start_from_beginning: bool,
    expected_session: Option<String>,
    series_continuation: Option<bool>,
    explicit_source_id: Option<String>,
    // A one-off choice from the title's own quality menu. It governs this
    // play only and is never stored.
    quality: Option<String>,
    state: State<'_, AppState>,
) -> Result<PlayCommandResult, String> {
    let session_id = uuid::Uuid::new_v4().to_string();
    match play_by_key(
        &state,
        PlayLaunchRequest {
            item: &item,
            start_from_beginning,
            session_id: &session_id,
            playlist: None,
            replace_session: expected_session.as_deref(),
            run_kind: series_continuation
                .unwrap_or(false)
                .then_some(PlaybackRunKind::Series),
            explicit_source_id: explicit_source_id.as_deref(),
            persist_explicit_choice: explicit_source_id.is_some(),
            quality_override: quality.as_deref(),
            resume_override_ms: None,
            osd_notice: None,
            steps_taken: 0,
            continues_automatic: false,
            player: None,
        },
    )
    .await
    {
        Ok(result) => Ok(result),
        Err(failure) if failure.kind == PlayFailureKind::Superseded => {
            Ok(PlayCommandResult::Superseded)
        }
        Err(failure) => Err(failure.message),
    }
}

#[tauri::command]
pub async fn get_playback_source_choice(
    request_id: String,
    state: State<'_, AppState>,
) -> Result<PlaybackSourceChoiceRequestDto, String> {
    state
        .playback_choices
        .lock()
        .await
        .request_at(&request_id, Instant::now())
        .ok_or_else(|| "this source choice expired or was superseded".to_string())
}

#[tauri::command]
pub async fn resolve_playback_source_choice(
    request_id: String,
    source_id: String,
    state: State<'_, AppState>,
) -> Result<PlayCommandResult, String> {
    let state: &AppState = &state;
    resolve_choice(
        state,
        &request_id,
        &source_id,
        |pending, source_id| async move {
            play_by_key_locked(
                state,
                PlayLaunchRequest {
                    item: &pending.item,
                    start_from_beginning: pending.start_from_beginning,
                    session_id: &pending.session_id,
                    playlist: pending.playlist,
                    replace_session: pending.replace_session.as_deref(),
                    run_kind: pending.run_kind,
                    explicit_source_id: Some(&source_id),
                    persist_explicit_choice: false,
                    quality_override: None,
                    resume_override_ms: None,
                    osd_notice: None,
                    steps_taken: 0,
                    continues_automatic: false,
                    player: None,
                },
            )
            .await
        },
        |end| report_playback_ended(state, end),
    )
    .await
}

#[tauri::command]
pub async fn cancel_playback_source_choice(
    request_id: String,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let state: &AppState = &state;
    Ok(cancel_choice(state, &request_id, |end| report_playback_ended(state, end)).await)
}

#[tauri::command]
pub async fn finish_playback_run(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let _play = state.play_lock.lock().await;
    let mut run = state.playback_run.lock().await;
    let cleared = run
        .as_ref()
        .is_some_and(|run| run.session_id == session_id);
    if cleared {
        *run = None;
    }
    drop(run);
    state
        .playback_choices
        .lock()
        .await
        .clear_for_session(&session_id);
    Ok(cleared)
}

const EPISODE_PAGE_SIZE: usize = 200;

async fn all_children(
    source: &std::sync::Arc<dyn MediaSource>,
    raw_key: &str,
) -> Result<Vec<ItemDto>, String> {
    let mut start = 0;
    let mut all = Vec::new();
    let mut previous_signature: Option<(usize, String, String)> = None;
    loop {
        let page = source.children(raw_key, start, EPISODE_PAGE_SIZE).await?;
        let count = page.len();
        if count == 0 {
            break;
        }
        let signature = (
            count,
            page.first()
                .map(|item| item.rating_key.clone())
                .unwrap_or_default(),
            page.last()
                .map(|item| item.rating_key.clone())
                .unwrap_or_default(),
        );
        if start > 0 && previous_signature.as_ref() == Some(&signature) {
            return Err("the server did not advance episode pagination".to_string());
        }
        previous_signature = Some(signature);
        all.extend(page);
        start += count;
        if count < EPISODE_PAGE_SIZE {
            break;
        }
    }
    Ok(all)
}

fn episode_item(item: &ItemDto) -> bool {
    item.media_type.as_deref() == Some("episode")
}

fn choose_next_episode(
    context: &EpisodeContext,
    seasons: &[(ItemDto, Vec<ItemDto>)],
) -> Option<ItemDto> {
    let current_season = seasons
        .iter()
        .position(|(season, _)| context.season_key.as_deref() == Some(&season.rating_key))
        .or_else(|| {
            context.season_index.and_then(|index| {
                seasons
                    .iter()
                    .position(|(season, _)| season.index == Some(index))
            })
        })?;
    let started_in_specials = seasons[current_season].0.index.or(context.season_index) == Some(0);

    for (position, (season, episodes)) in seasons.iter().enumerate().skip(current_season) {
        if position > current_season && !started_in_specials && season.index == Some(0) {
            continue;
        }
        if position == current_season {
            let current_episode = episodes
                .iter()
                .position(|episode| episode.rating_key == context.item_key)
                .or_else(|| {
                    context.episode_index.and_then(|index| {
                        episodes
                            .iter()
                            .position(|episode| episode.index == Some(index))
                    })
                })?;
            if let Some(next) = episodes
                .iter()
                .skip(current_episode + 1)
                .find(|episode| episode_item(episode) && episode.rating_key != context.item_key)
            {
                return Some(next.clone());
            }
        } else if let Some(next) = episodes
            .iter()
            .find(|episode| episode_item(episode) && episode.rating_key != context.item_key)
        {
            return Some(next.clone());
        }
    }
    None
}

fn current_season_position(context: &EpisodeContext, seasons: &[ItemDto]) -> Option<usize> {
    seasons
        .iter()
        .position(|season| context.season_key.as_deref() == Some(&season.rating_key))
        .or_else(|| {
            context.season_index.and_then(|index| {
                seasons
                    .iter()
                    .position(|season| season.index == Some(index))
            })
        })
}

fn hierarchy_parent_backings(item: &ItemDto, show: bool) -> Vec<BackingRef> {
    let children = playback_backings(item);
    let mut parents = children
        .into_iter()
        .filter_map(|child| {
            let rating_key = if show {
                child.grandparent_rating_key.clone()
            } else {
                child.parent_rating_key.clone()
            }?;
            Some(BackingRef {
                source_id: child.source_id,
                rating_key,
                parent_rating_key: if show {
                    None
                } else {
                    child.grandparent_rating_key.clone()
                },
                grandparent_rating_key: None,
            })
        })
        .collect::<Vec<_>>();
    parents.sort_by(|left, right| {
        left.source_id
            .cmp(&right.source_id)
            .then_with(|| left.rating_key.cmp(&right.rating_key))
    });
    parents.dedup_by(|left, right| {
        left.source_id == right.source_id && left.rating_key == right.rating_key
    });
    parents
}

fn synthetic_hierarchy_canonical(media_type: &str, backings: &[BackingRef]) -> String {
    format!(
        "{media_type}:{}",
        backings
            .iter()
            .map(|backing| format!("{}:{}", backing.source_id, backing.rating_key))
            .collect::<Vec<_>>()
            .join("|")
    )
}

async fn next_merged_episode(
    state: &AppState,
    current: &ItemDto,
) -> Result<Option<ItemDto>, String> {
    let show_backings = hierarchy_parent_backings(current, true);
    let season_backings = hierarchy_parent_backings(current, false);
    if show_backings.is_empty() || season_backings.is_empty() {
        return Ok(None);
    }
    let show_canonical = synthetic_hierarchy_canonical("show", &show_backings);
    let mut seasons = fetch_merged_children(state, &show_backings, &show_canonical, "show")
        .await?
        .into_iter()
        .filter(|item| item.media_type.as_deref() == Some("season"))
        .collect::<Vec<_>>();
    sort_hierarchy_children(&mut seasons);

    let current_season = seasons
        .iter()
        .position(|season| {
            season.backing.as_ref().is_some_and(|backings| {
                backings.iter().any(|season_backing| {
                    season_backings.iter().any(|current_backing| {
                        season_backing.source_id == current_backing.source_id
                            && season_backing.rating_key == current_backing.rating_key
                    })
                })
            })
        })
        .or_else(|| {
            current.parent_index.and_then(|index| {
                seasons
                    .iter()
                    .position(|season| season.index == Some(index))
            })
        });
    let Some(current_season) = current_season else {
        return Ok(None);
    };

    let context = EpisodeContext {
        item_key: current.rating_key.clone(),
        season_key: current.parent_rating_key.clone(),
        show_key: current.grandparent_rating_key.clone(),
        episode_index: current.index,
        season_index: current.parent_index,
    };
    let started_in_specials = seasons[current_season].index.or(current.parent_index) == Some(0);
    let mut catalog = Vec::new();
    for (position, season) in seasons.into_iter().enumerate().skip(current_season) {
        if position > current_season && !started_in_specials && season.index == Some(0) {
            continue;
        }
        let backings = playback_backings(&season);
        let canonical = season
            .canonical_id
            .clone()
            .unwrap_or_else(|| synthetic_hierarchy_canonical("season", &backings));
        let episodes = fetch_merged_children(state, &backings, &canonical, "season").await?;
        catalog.push((season, episodes));
        if let Some(next) = choose_next_episode(&context, &catalog) {
            return Ok(Some(next));
        }
    }
    Ok(None)
}

async fn next_episode_impl(state: &AppState, item_key: &str) -> Result<Option<ItemDto>, String> {
    let active_item = state
        .active_playback_item
        .lock()
        .await
        .as_ref()
        .map(|(_, item)| item.clone());
    if let Some(item) = active_item.filter(|item| {
        item.rating_key == item_key
            && item.media_type.as_deref() == Some("episode")
            && item.backing.as_ref().is_some_and(|backings| {
                backings.len() > 1 || (backings.len() == 1 && item.canonical_id.is_some())
            })
    }) {
        return next_merged_episode(state, &item).await;
    }
    let (source, raw_item_key) = state.registry.lock().await.route(item_key)?;
    let Some(context) = source.episode_context(&raw_item_key).await? else {
        return Ok(None);
    };
    let (Some(show_key), Some(_season_key)) =
        (context.show_key.as_deref(), context.season_key.as_deref())
    else {
        return Ok(None);
    };

    let (show_source, raw_show_key) = state.registry.lock().await.route(show_key)?;
    if show_source.id() != source.id() {
        return Err("episode hierarchy crossed media sources".to_string());
    }
    let mut seasons = all_children(&show_source, &raw_show_key)
        .await?
        .into_iter()
        .filter(|item| item.media_type.as_deref() == Some("season"))
        .collect::<Vec<_>>();
    seasons.sort_by_key(|season| season.index.unwrap_or(u32::MAX));
    let Some(current_season) = current_season_position(&context, &seasons) else {
        return Ok(None);
    };
    let started_in_specials = seasons[current_season].index.or(context.season_index) == Some(0);

    let mut catalog = Vec::new();
    for (position, season) in seasons.into_iter().enumerate().skip(current_season) {
        if position > current_season && !started_in_specials && season.index == Some(0) {
            continue;
        }
        let (season_source, raw_season_key) =
            state.registry.lock().await.route(&season.rating_key)?;
        if season_source.id() != source.id() {
            return Err("episode hierarchy crossed media sources".to_string());
        }
        let episodes = all_children(&season_source, &raw_season_key).await?;
        catalog.push((season, episodes));
        if let Some(next) = choose_next_episode(&context, &catalog) {
            return Ok(Some(next));
        }
    }
    Ok(None)
}

#[tauri::command]
pub async fn next_episode(
    item_key: String,
    session_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Option<ItemDto>, String> {
    if let Some(expected) = session_id.as_deref() {
        let active = state.active_playback_session.lock().await;
        if active.as_deref() != Some(expected) {
            return Ok(None);
        }
    }
    next_episode_impl(&state, &item_key).await
}

// ---- read-only server playlists -----------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPlaylistGroupDto {
    pub source_id: String,
    pub source_name: String,
    pub source_kind: String,
    /// False only when this source's playlist discovery failed. A successful
    /// empty list remains available and is distinguishable in the UI.
    pub available: bool,
    pub playlists: Vec<crate::source::PlaylistDto>,
}

/// List each source independently so one offline server leaves an unavailable
/// group in place without hiding healthy servers' playlists. Calls run in
/// parallel: several 15-second source timeouts must not serialize into a long
/// frozen sidebar load.
#[tauri::command]
pub async fn get_server_playlists(
    state: State<'_, AppState>,
) -> Result<Vec<ServerPlaylistGroupDto>, String> {
    crate::durable::ensure_commands_ready()?;
    let sources = state.registry.lock().await.all().to_vec();
    let mut groups: Vec<_> = sources
        .iter()
        .map(|source| ServerPlaylistGroupDto {
            source_id: source.id(),
            source_name: source.name(),
            source_kind: source.kind().to_string(),
            available: false,
            playlists: Vec::new(),
        })
        .collect();
    let mut tasks = tokio::task::JoinSet::new();
    for (index, source) in sources.into_iter().enumerate() {
        tasks.spawn(async move { (index, source.playlists().await) });
    }
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((index, Ok(playlists))) => {
                groups[index].available = true;
                groups[index].playlists = playlists;
            }
            Ok((_index, Err(_))) => {}
            Err(error) => eprintln!("vela: server playlist discovery task failed: {error}"),
        }
    }
    Ok(groups)
}

async fn fetch_server_playlist_items(
    state: &AppState,
    playlist_key: &str,
) -> Result<Vec<ItemDto>, String> {
    let (source, raw) = state.registry.lock().await.route(playlist_key)?;
    source.playlist_items(&raw).await
}

#[tauri::command]
pub async fn get_server_playlist_items(
    key: String,
    state: State<'_, AppState>,
) -> Result<Vec<ItemDto>, String> {
    fetch_server_playlist_items(&state, &key).await
}

// ---- Vela playlists ------------------------------------------------------

fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

async fn playlist_store<T, F>(operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|error| format!("playlist task failed: {error}"))?
}

#[tauri::command]
pub async fn playlist_list() -> Result<Vec<crate::playlists::PlaylistSummary>, String> {
    playlist_store(crate::playlists::list).await
}

#[tauri::command]
pub async fn playlist_get(
    id: String,
    state: State<'_, AppState>,
) -> Result<crate::playlists::PlaylistView, String> {
    crate::durable::ensure_commands_ready()?;
    let lookup = id.clone();
    let playlist = playlist_store(move || crate::playlists::get(&lookup)).await?;
    let live_sources = state.registry.lock().await.ids().into_iter().collect();
    Ok(crate::playlists::view(playlist, &live_sources))
}

#[tauri::command]
pub async fn playlist_create(name: String) -> Result<crate::playlists::Playlist, String> {
    let now_ms = unix_now_ms();
    playlist_store(move || crate::playlists::create(name, now_ms)).await
}

#[tauri::command]
pub async fn playlist_rename(
    id: String,
    name: String,
) -> Result<crate::playlists::Playlist, String> {
    let now_ms = unix_now_ms();
    playlist_store(move || crate::playlists::rename(id, name, now_ms)).await
}

#[tauri::command]
pub async fn playlist_delete(id: String) -> Result<(), String> {
    playlist_store(move || crate::playlists::delete(id)).await
}

#[tauri::command]
pub async fn playlist_add_items(
    id: String,
    items: Vec<ItemDto>,
    state: State<'_, AppState>,
) -> Result<crate::playlists::Playlist, String> {
    let stored_items = {
        let registry = state.registry.lock().await;
        items
            .into_iter()
            .map(|item| {
                let source_name = registry.get(&item.source_id).map(|source| source.name());
                (item, source_name)
            })
            .collect()
    };
    let now_ms = unix_now_ms();
    playlist_store(move || crate::playlists::add_items(id, stored_items, now_ms)).await
}

#[tauri::command]
pub async fn playlist_remove_item(
    id: String,
    entry_id: String,
) -> Result<crate::playlists::Playlist, String> {
    let now_ms = unix_now_ms();
    playlist_store(move || crate::playlists::remove_item(id, entry_id, now_ms)).await
}

#[tauri::command]
pub async fn playlist_reorder(
    id: String,
    entry_id: String,
    to_index: usize,
) -> Result<crate::playlists::Playlist, String> {
    let now_ms = unix_now_ms();
    playlist_store(move || crate::playlists::reorder(id, entry_id, to_index, now_ms)).await
}

async fn clear_playlist_cursor_if(state: &AppState, expected_session: &str) {
    let mut cursor = state.playlist_cursor.lock().await;
    if cursor_matches_session(cursor.as_ref(), expected_session) {
        *cursor = None;
    }
    drop(cursor);
    let mut run = state.playback_run.lock().await;
    if run.as_ref().is_some_and(|run| {
        run.session_id == expected_session
            && matches!(
                run.kind,
                PlaybackRunKind::VelaPlaylist | PlaybackRunKind::ServerPlaylist
            )
    }) {
        *run = None;
    }
}

/// Atomically prove that no newer play replaced this completed session and,
/// for a playlist, clear only its exact terminal cursor. The active session is
/// deliberately retained so the frontend can conditionally replace it with
/// the Continue Playing successor.
async fn finish_sequence_if_current(state: &AppState, ended_session: &str) -> bool {
    let _play = state.play_lock.lock().await;
    if !active_session_matches(state, ended_session).await {
        return false;
    }
    let mut cursor = state.playlist_cursor.lock().await;
    match cursor.as_ref() {
        None => true,
        Some(current) if current.session_id == ended_session => {
            *cursor = None;
            drop(cursor);
            let mut run = state.playback_run.lock().await;
            if run
                .as_ref()
                .is_some_and(|run| run.session_id == ended_session)
            {
                *run = None;
            }
            true
        }
        Some(_) => false,
    }
}

fn next_playlist_index<'a>(
    mut entry_ids: impl Iterator<Item = &'a str>,
    item_count: usize,
    cursor: &PlaylistCursor,
) -> usize {
    entry_ids
        .position(|entry_id| entry_id == cursor.entry_id)
        .map_or(cursor.index.min(item_count), |index| index + 1)
}

async fn play_playlist_entries(
    state: &AppState,
    playlist_id: String,
    items: Vec<crate::playlists::PlaylistEntry>,
    start_index: usize,
    start_from_beginning: bool,
    replace_session: Option<&str>,
) -> Result<PlayCommandResult, String> {
    if start_index >= items.len() {
        return Err("playlist position is out of range".to_string());
    }

    let mut last_unavailable = None;
    for (index, entry) in items.into_iter().enumerate().skip(start_index) {
        let session_id = uuid::Uuid::new_v4().to_string();
        let location = PlaylistLocation {
            owner: PlaylistOwner::Vela,
            playlist_id: playlist_id.clone(),
            entry_id: entry.id,
            index,
        };
        let beginning = start_from_beginning && index == start_index;
        match play_by_key(
            state,
            PlayLaunchRequest {
                item: &entry.item,
                start_from_beginning: beginning,
                session_id: &session_id,
                playlist: Some(location),
                replace_session,
                run_kind: Some(PlaybackRunKind::VelaPlaylist),
                explicit_source_id: None,
                persist_explicit_choice: false,
                quality_override: None,
                resume_override_ms: None,
                osd_notice: None,
                steps_taken: 0,
                continues_automatic: false,
            player: None,
            },
        )
        .await
        {
            Ok(result) => return Ok(result),
            Err(failure) if failure.kind == PlayFailureKind::Unavailable => {
                last_unavailable = Some(failure.message);
            }
            Err(failure) if failure.kind == PlayFailureKind::Superseded => {
                return Ok(PlayCommandResult::Superseded)
            }
            Err(failure) => return Err(failure.message),
        }
    }
    Err(last_unavailable.unwrap_or_else(|| "playlist has no playable items".to_string()))
}

async fn play_playlist_from(
    state: &AppState,
    playlist_id: String,
    start_index: usize,
    start_from_beginning: bool,
    replace_session: Option<&str>,
) -> Result<PlayCommandResult, String> {
    let lookup = playlist_id.clone();
    let playlist = playlist_store(move || crate::playlists::get(&lookup)).await?;
    play_playlist_entries(
        state,
        playlist_id,
        playlist.items,
        start_index,
        start_from_beginning,
        replace_session,
    )
    .await
}

#[tauri::command]
pub async fn playlist_play(
    id: String,
    start_index: usize,
    start_from_beginning: bool,
    state: State<'_, AppState>,
) -> Result<PlayCommandResult, String> {
    play_playlist_from(&state, id, start_index, start_from_beginning, None).await
}

async fn play_server_playlist_entries(
    state: &AppState,
    playlist_key: String,
    items: Vec<ItemDto>,
    start_index: usize,
    start_from_beginning: bool,
    replace_session: Option<&str>,
) -> Result<PlayCommandResult, String> {
    if start_index >= items.len() {
        return Err("server playlist position is out of range".to_string());
    }
    let mut last_unavailable = None;
    for (index, item) in items.into_iter().enumerate().skip(start_index) {
        let session_id = uuid::Uuid::new_v4().to_string();
        let location = PlaylistLocation {
            owner: PlaylistOwner::Server,
            playlist_id: playlist_key.clone(),
            entry_id: item.rating_key.clone(),
            index,
        };
        let beginning = start_from_beginning && index == start_index;
        match play_by_key(
            state,
            PlayLaunchRequest {
                item: &item,
                start_from_beginning: beginning,
                session_id: &session_id,
                playlist: Some(location),
                replace_session,
                run_kind: Some(PlaybackRunKind::ServerPlaylist),
                explicit_source_id: None,
                persist_explicit_choice: false,
                quality_override: None,
                resume_override_ms: None,
                osd_notice: None,
                steps_taken: 0,
                continues_automatic: false,
            player: None,
            },
        )
        .await
        {
            Ok(result) => return Ok(result),
            Err(failure) if failure.kind == PlayFailureKind::Unavailable => {
                last_unavailable = Some(failure.message);
            }
            Err(failure) if failure.kind == PlayFailureKind::Superseded => {
                return Ok(PlayCommandResult::Superseded)
            }
            Err(failure) => return Err(failure.message),
        }
    }
    Err(last_unavailable.unwrap_or_else(|| "server playlist has no playable items".to_string()))
}

#[tauri::command]
pub async fn server_playlist_play(
    key: String,
    start_index: usize,
    start_from_beginning: bool,
    state: State<'_, AppState>,
) -> Result<PlayCommandResult, String> {
    let items = fetch_server_playlist_items(&state, &key).await?;
    play_server_playlist_entries(
        &state,
        key,
        items,
        start_index,
        start_from_beginning,
        None,
    )
    .await
}

/// Persist local completion for a joined clean EOF. The caller holds
/// `watch_edit_lock`, keeping this admission ordered with explicit watched-
/// state edits and the later best-effort server synchronization.
/// If the tracker has not sent the first refresh, this boundary owns it:
/// even immediately answered local reads must see the admitted settings. It
/// goes out once admission has been tried, whatever the outcome: a failed
/// write, or a newer session that owns the item, leaves Home showing what the
/// settings hold, but the page still hears that the play ended. The tracker
/// never waits for the dispatcher, and settings I/O runs off the async
/// runtime's workers.
pub(crate) async fn admit_clean_completion(
    completion: &PlaybackCompletion,
    refresh: impl FnOnce(),
) -> Result<bool, String> {
    admit_clean_completion_with(completion.clone(), config::update, refresh).await
}

type CleanCompletionChange =
    Box<dyn FnOnce(&mut config::AppConfig) -> Result<bool, String> + Send>;

/// The real admission/refresh boundary, with the settings writer supplied so a
/// test can hold the write and answer the refresh's local reads immediately.
async fn admit_clean_completion_with(
    completion: PlaybackCompletion,
    update: impl FnOnce(CleanCompletionChange) -> Result<bool, String> + Send + 'static,
    refresh: impl FnOnce(),
) -> Result<bool, String> {
    let first_report_sent = completion.first_report_sent;
    let admitted = tauri::async_runtime::spawn_blocking(move || {
        update(Box::new(move |cfg| {
            Ok(crate::recents::complete_clean_session(
                cfg,
                &completion.item_key,
                completion.watch_key.as_deref(),
                &completion.session_id,
                completion.started_at_ms,
            ))
        }))
    })
    .await
    .map_err(|_| "clean playback completion worker failed".to_string())
    .and_then(|admitted| admitted);
    if !first_report_sent {
        refresh();
    }
    admitted
}

/// The first clean-end refresh, shared by admission and queue eviction. No
/// successor verdict is known yet; only the final dispatcher report owns it.
pub(crate) fn first_clean_end_report(completion: &PlaybackCompletion) -> serde_json::Value {
    let source_id = completion.item_key.split_once(':')
        .map(|(source, _)| source).unwrap_or_default();
    serde_json::json!({
        "sourceId": source_id,
        "itemKey": completion.item_key,
        "sessionId": completion.session_id,
        "runOver": false,
        "failedToStart": false,
    })
}

/// Best-effort all-backing half of a locally admitted clean completion. The
/// immutable title identities were captured when this exact session launched.
/// The caller retains `watch_edit_lock` across this await; a later user edit
/// therefore wins. A proven clean EOF is never rolled back when every provider
/// is unavailable.
pub(crate) async fn mark_clean_completion_played(
    state: &AppState,
    completion: &PlaybackCompletion,
) -> WatchStateMutationDto {
    let backings = completion_watch_backings(completion);
    let prepared = prepare_watch_mutations(&state.registry, &backings).await;
    execute_watch_mutations(prepared, true).await
}

fn emit_source_choice_required(state: &AppState, request_id: &str) {
    use tauri::Emitter;
    if let Some(app) = state.app_handle.get() {
        let _ = app.emit(
            "source-choice-required",
            serde_json::json!({ "requestId": request_id }),
        );
    }
}

/// What follows a clean end of file, as [`advance_playlist`] leaves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterCleanEnd {
    /// The run genuinely ended: the frontend may apply Continue Playing.
    ContinuePlaying,
    /// A successor was started or is being chosen, or another play replaced
    /// this one.
    Successor,
    /// Nothing follows and Continue Playing does not apply: the backend could
    /// not start the run's successor, or no play is active at all (a launch
    /// that replaced the ended play failed and was undone). The run is over.
    RunOver,
}

/// The completion dispatcher's `playback-ended` for a clean end, once
/// [`advance_playlist`] has answered `after`: its ids, whether the run is over
/// (`RunOver`), and whether a successor is coming (`Successor`: another play
/// is active, or one is being chosen). The page leaves the player's
/// fullscreen on the first and keeps it on the second, also while that play
/// has no view yet or plays in mpv's own window (review finding pc-2); a
/// choice that then ends without a play reports the end of the run itself
/// (`report_choice_end`). `successor` is always sent, true or false, and only
/// in this report: it is how the page tells the dispatcher's report from a
/// play's own (`endLeavesPlayerFullscreen`). Ids and flags only: never a URL,
/// a title or a path.
pub(crate) fn clean_end_report(completion: &PlaybackCompletion, after: AfterCleanEnd) -> serde_json::Value {
    let source_id = completion
        .item_key
        .split_once(':')
        .map(|(source, _)| source)
        .unwrap_or_default();
    serde_json::json!({
        "sourceId": source_id,
        "itemKey": completion.item_key.clone(),
        "sessionId": completion.session_id.clone(),
        "runOver": after == AfterCleanEnd::RunOver,
        "successor": after == AfterCleanEnd::Successor,
    })
}

/// The run's successor could not be started: the run is over unless another
/// play has replaced the ended one meanwhile.
async fn successor_failed(state: &AppState, ended_session: &str) -> AfterCleanEnd {
    clear_playlist_cursor_if(state, ended_session).await;
    let active = state.active_playback_session.lock().await;
    if end_is_run_over(false, active.as_deref(), ended_session) {
        AfterCleanEnd::RunOver
    } else {
        AfterCleanEnd::Successor
    }
}

/// The ended play is not the active one: another play is, and it is the
/// successor; or no play is active at all, and nothing is coming. A successor
/// the page would start names the ended play as the one it replaces and would
/// be refused, so Continue Playing does not apply either (review finding
/// pc-2).
async fn replaced_or_over(state: &AppState) -> AfterCleanEnd {
    if state.active_playback_session.lock().await.is_some() {
        AfterCleanEnd::Successor
    } else {
        AfterCleanEnd::RunOver
    }
}

async fn finish_or_replaced(state: &AppState, ended_session: &str) -> AfterCleanEnd {
    if finish_sequence_if_current(state, ended_session).await {
        AfterCleanEnd::ContinuePlaying
    } else {
        replaced_or_over(state).await
    }
}

/// A successor the dispatcher asked for has been started, or is being
/// chosen; or it was refused because the ended play is no longer the active
/// one (`replaced_or_over`). A choice keeps the run going while the user
/// makes it; if it ends without a play, `cancel_choice` or `resolve_choice`
/// reports the end of the run (review finding pc-2).
async fn after_successor(state: &AppState, result: PlayCommandResult) -> AfterCleanEnd {
    match result {
        PlayCommandResult::Started { .. } => AfterCleanEnd::Successor,
        PlayCommandResult::Superseded => replaced_or_over(state).await,
        PlayCommandResult::SourceChoiceRequired { request } => {
            emit_source_choice_required(state, &request.request_id);
            AfterCleanEnd::Successor
        }
    }
}

/// Handle one fully-finished clean EOF. Says `ContinuePlaying` only when the
/// exact active single item or playlist genuinely ended, authorizing the
/// frontend to apply Continue Playing, and `RunOver` when a playlist's
/// successor could not be started or no play is active any more. The UUID
/// prevents queued older work from replacing a newer manual play.
pub(crate) async fn advance_playlist(state: &AppState, ended_session: &str) -> AfterCleanEnd {
    if state
        .playback_choices
        .lock()
        .await
        .mark_manual_pending(Instant::now())
    {
        return AfterCleanEnd::Successor;
    }
    let cursor = state.playlist_cursor.lock().await.clone();
    let Some(cursor) = cursor else {
        return finish_or_replaced(state, ended_session).await;
    };
    if cursor.session_id != ended_session {
        return replaced_or_over(state).await;
    };
    if cursor.owner == PlaylistOwner::Server {
        let items = match fetch_server_playlist_items(state, &cursor.playlist_id).await {
            Ok(items) => items,
            Err(_) => return successor_failed(state, ended_session).await,
        };
        let next_index = cursor.index.saturating_add(1);
        if next_index >= items.len() {
            return finish_or_replaced(state, ended_session).await;
        }
        return match play_server_playlist_entries(
            state,
            cursor.playlist_id,
            items,
            next_index,
            false,
            Some(ended_session),
        )
        .await
        {
            Ok(result) => after_successor(state, result).await,
            Err(error) => {
                eprintln!("vela: server playlist auto-advance stopped: {error}");
                successor_failed(state, ended_session).await
            }
        };
    }
    let lookup = cursor.playlist_id.clone();
    let playlist = match playlist_store(move || crate::playlists::get(&lookup)).await {
        Ok(playlist) => playlist,
        Err(_) => return successor_failed(state, ended_session).await,
    };
    let next_index = next_playlist_index(
        playlist.items.iter().map(|entry| entry.id.as_str()),
        playlist.items.len(),
        &cursor,
    );
    if next_index >= playlist.items.len() {
        return finish_or_replaced(state, ended_session).await;
    }
    // Use the same freshly-read snapshot that produced `next_index`. A second
    // read here would let an edit between the reads invalidate the stable-entry
    // anchor and turn the derived numeric index into a different item.
    match play_playlist_entries(
        state,
        cursor.playlist_id,
        playlist.items,
        next_index,
        false,
        Some(ended_session),
    )
    .await
    {
        Ok(result) => after_successor(state, result).await,
        Err(error) => {
            eprintln!("vela: playlist auto-advance stopped: {error}");
            successor_failed(state, ended_session).await
        }
    }
}

// ---- helpers -------------------------------------------------------------

/// Choose the mpv start position. An explicit beginning request overrides
/// both server progress and Vela's local fallback; otherwise the server is the
/// watch-state authority and the local stamp fills only a zero server offset.
fn playback_start_ms(
    start_from_beginning: bool,
    server_resume_ms: u64,
    local_resume_ms: u64,
) -> u64 {
    if start_from_beginning {
        0
    } else if server_resume_ms > 0 {
        server_resume_ms
    } else {
        local_resume_ms
    }
}

/// Run a side effect only when playback fully launched. Keeping this boundary
/// explicit prevents a resolve, spawn, or tracker-setup error from mutating
/// recents or Continue Watching tombstones.
fn after_successful_play<T>(
    result: Result<T, String>,
    on_success: impl FnOnce(),
) -> Result<T, String> {
    if result.is_ok() {
        on_success();
    }
    result
}

/// What a play that started leaves behind: its window, in the record the next
/// play opens its window from (`PlaybackWindowRecord::publish`), then
/// `on_success`. A play that did not start publishes nothing, so the record
/// of the plays that did start stays in place through any number of failed
/// launches.
fn publish_started_play<T>(
    played: Result<T, String>,
    window_session: &std::sync::Mutex<PlaybackWindowRecord>,
    launched: PlaybackWindowSession,
    on_success: impl FnOnce(),
) -> Result<T, String> {
    after_successful_play(played, || {
        window_session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .publish(launched);
        on_success();
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum PlayStartState {
    #[default]
    Pending,
    Succeeded,
    Failed,
}

#[derive(Default)]
struct PlayStartGate {
    state: std::sync::Mutex<PlayStartState>,
    changed: std::sync::Condvar,
}

impl PlayStartGate {
    fn wait_succeeded(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while *state == PlayStartState::Pending {
            state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        *state == PlayStartState::Succeeded
    }

    fn finish(&self, next: PlayStartState) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *state != PlayStartState::Pending {
            return;
        }
        *state = next;
        drop(state);
        self.changed.notify_all();
    }

    fn succeed(&self) {
        self.finish(PlayStartState::Succeeded);
    }

    fn fail(&self) {
        self.finish(PlayStartState::Failed);
    }
}

/// Cancellation and every early error must release a tracker that is waiting
/// to finish its session, even though no start record will be written.
struct OpenPlayStartGateOnDrop(std::sync::Arc<PlayStartGate>);

impl Drop for OpenPlayStartGateOnDrop {
    fn drop(&mut self) {
        self.0.fail();
    }
}

/// Run `f` over each source, concatenating results. A failing source is always
/// tolerated when some source returns content. When the combined result is
/// empty, behavior depends on `error_on_empty`:
///   * `true` (Home/sections): surface a source error rather than a misleading
///     empty view (e.g. an empty local source masking a failing remote).
///   * `false` (search): an empty result is a legitimate "no matches" as long as
///     *some* source succeeded — only error if every source failed.
async fn aggregate<T, F, Fut>(
    sources: Vec<std::sync::Arc<dyn crate::source::MediaSource>>,
    error_on_empty: bool,
    f: F,
) -> Result<Vec<T>, String>
where
    F: Fn(std::sync::Arc<dyn crate::source::MediaSource>) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<T>, String>>,
{
    if sources.is_empty() {
        return Err("not authenticated".into());
    }
    let mut out = Vec::new();
    let mut last_err = None;
    let mut any_ok = false;
    for s in sources {
        match f(s).await {
            Ok(mut v) => {
                any_ok = true;
                out.append(&mut v);
            }
            Err(e) => last_err = Some(e),
        }
    }
    if !out.is_empty() {
        Ok(out) // have content: show it, tolerating any failed source
    } else if error_on_empty {
        match last_err {
            Some(e) => Err(e), // empty + a source failed → surface it
            None => Ok(out),   // genuinely empty, no errors
        }
    } else if any_ok {
        Ok(out) // search: a source succeeded with no matches → legitimately empty
    } else {
        Err(last_err.unwrap_or_else(|| "no sources available".into())) // all failed
    }
}

fn validate_section_type(section_type: &str) -> Result<(), String> {
    if matches!(section_type, "movie" | "show" | "video") {
        Ok(())
    } else {
        Err("unsupported library section type".into())
    }
}

fn validate_sort(sort: Option<String>) -> Result<Option<String>, String> {
    match sort {
        Some(s) if ALLOWED_SORTS.contains(&s.as_str()) => Ok(Some(s)),
        Some(_) => Err("unsupported sort".into()),
        None => Ok(None),
    }
}

fn clamp_page_size(size: usize) -> usize {
    size.clamp(1, MAX_PAGE_SIZE)
}

/// reqwest client for plex.tv auth calls, with a timeout so linking can't hang.
fn plextv_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())
}

/// Extract a named attribute from the first element that carries it, using a
/// real XML parser (handles whitespace, quote style, and entity escaping that a
/// naive string search would get wrong).
fn attr(xml: &str, name: &str) -> Option<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                for a in e.attributes().flatten() {
                    if a.key.as_ref() == name.as_bytes() {
                        return a
                            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .ok()
                            .map(|v| v.into_owned());
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "run_over_tests.rs"]
mod run_over_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_certificate_check_requires_both_https_and_the_setting() {
        for (check_on, url, expected) in [
            (true, "https://media.invalid/stream", true),
            (true, "http://media.invalid/stream", false),
            (false, "https://media.invalid/stream", false),
            (false, "http://media.invalid/stream", false),
        ] {
            assert_eq!(
                playback_certificate_checked(check_on, url),
                expected,
                "certificate checked: setting={check_on}, url={url}"
            );
        }
    }

    fn linked_server(name: &str, machine_identifier: &str) -> PlexServer {
        PlexServer {
            name: name.to_string(),
            host: format!("{machine_identifier}.plex.direct"),
            port: 32400,
            scheme: "https".to_string(),
            uri: format!("https://{machine_identifier}.plex.direct:32400"),
            local: false,
            relay: false,
            machine_identifier: machine_identifier.to_string(),
            version: "1.0".to_string(),
        }
    }

    fn source_config(id: &str) -> SourceConfig {
        SourceConfig {
            id: id.to_string(),
            kind: "plex".to_string(),
            name: id.to_string(),
            base_url: format!("https://{id}.example:32400"),
            access_token: Some(format!("token-{id}")),
            api_key: None,
            user_id: None,
            device_id: Some(format!("client-{id}")),
            machine_identifier: Some(format!("machine-{id}")),
        }
    }

    fn connected_session(created_at: Instant, id: &str) -> PlexLinkSession {
        PlexLinkSession::Connected {
            created_at,
            client_identifier: format!("client-{id}"),
            source: SourceDto {
                id: id.to_string(),
                name: id.to_string(),
                kind: "plex".to_string(),
            },
        }
    }

    fn completion(session_id: &str, item_key: &str) -> PlaybackCompletion {
        PlaybackCompletion {
            session_id: session_id.to_string(),
            item_key: item_key.to_string(),
            first_report_sent: false,
            watch_key: None,
            started_at_ms: 10,
            watch_backings: backing_for_namespaced_key(item_key).into_iter().collect(),
            media_type: Some("episode".to_string()),
        }
    }

    fn catalog_item(key: &str, media_type: &str, index: u32, played: bool) -> ItemDto {
        ItemDto {
            rating_key: key.to_string(),
            title: key.to_string(),
            year: None,
            summary: None,
            duration_ms: None,
            media_type: Some(media_type.to_string()),
            poster: None,
            series_poster: None,
            backdrop: None,
            view_offset_ms: None,
            played: Some(played),
            last_watched_at_ms: None,
            added_at_ms: None,
            index: Some(index),
            parent_index: None,
            grandparent_title: None,
            parent_title: None,
            parent_rating_key: None,
            grandparent_rating_key: None,
            source_id: "test".to_string(),
            provider_ids: vec![],
            backing: None,
            canonical_id: None,
            watch_key: None,
            detail_key: None,
        }
    }

    struct WatchTestSource {
        id: &'static str,
        name: &'static str,
        fail: bool,
        calls: std::sync::Arc<std::sync::Mutex<Vec<(String, bool)>>>,
        in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        max_in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl crate::source::MediaSource for WatchTestSource {
        fn id(&self) -> String {
            self.id.to_string()
        }
        fn name(&self) -> String {
            self.name.to_string()
        }
        fn kind(&self) -> &'static str {
            "plex"
        }
        async fn sections(&self) -> Result<Vec<SectionDto>, String> {
            Ok(vec![])
        }
        async fn hubs(&self) -> Result<Vec<HubDto>, String> {
            Ok(vec![])
        }
        async fn items(
            &self,
            _key: &str,
            _ty: &str,
            _sort: Option<&str>,
            _start: usize,
            _size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn search(&self, _query: &str) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn children(
            &self,
            _key: &str,
            _start: usize,
            _size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn resolve_stream(
            &self,
            _key: &str,
            _duration_ms: Option<u64>,
            _include_markers: bool,
            _quality: &str,
        ) -> Result<crate::source::StreamResolution, String> {
            Err("not used".to_string())
        }
        async fn mark_played(&self, item_key: &str, played: bool) -> Result<(), String> {
            let active = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(active, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.calls
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push((item_key.to_string(), played));
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            if self.fail {
                Err("provider failure https://secret.invalid/?token=do-not-leak".to_string())
            } else {
                Ok(())
            }
        }
    }

    /// Records every teardown it is asked for, and can be made to hang so the
    /// teardown deadline itself is observable.
    struct TranscodeTestSource {
        stopped: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        hang: bool,
    }

    impl TranscodeTestSource {
        /// Returns the source behind the trait object the slot stores, plus the
        /// log of sessions it was asked to stop.
        fn build() -> (
            std::sync::Arc<dyn crate::source::MediaSource>,
            std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        ) {
            let stopped = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let source: std::sync::Arc<dyn crate::source::MediaSource> =
                std::sync::Arc::new(TranscodeTestSource {
                    stopped: stopped.clone(),
                    hang: false,
                });
            (source, stopped)
        }
    }

    #[async_trait::async_trait]
    impl crate::source::MediaSource for TranscodeTestSource {
        fn id(&self) -> String {
            "transcoder".to_string()
        }
        fn name(&self) -> String {
            "Transcoder".to_string()
        }
        fn kind(&self) -> &'static str {
            "plex"
        }
        async fn sections(&self) -> Result<Vec<SectionDto>, String> {
            Ok(vec![])
        }
        async fn hubs(&self) -> Result<Vec<HubDto>, String> {
            Ok(vec![])
        }
        async fn items(
            &self,
            _key: &str,
            _ty: &str,
            _sort: Option<&str>,
            _start: usize,
            _size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn search(&self, _query: &str) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn children(
            &self,
            _key: &str,
            _start: usize,
            _size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn resolve_stream(
            &self,
            _key: &str,
            _duration_ms: Option<u64>,
            _include_markers: bool,
            _quality: &str,
        ) -> Result<crate::source::StreamResolution, String> {
            Err("not used".to_string())
        }
        async fn stop_transcode(&self, session: &str) {
            if self.hang {
                // Longer than any deadline the caller could reasonably set.
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
            self.stopped
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(session.to_string());
        }
    }

    /// Finding or-1: Automatic could take exactly ONE step. The sampler spawned
    /// only when the resolved quality was `automatic`, and a step-down
    /// relaunches at a CONCRETE tier — so no replacement was ever watched, and
    /// the cap, the cooldown and the carried step count were unreachable code.
    #[test]
    fn a_step_down_replacement_is_still_managed_by_automatic() {
        // The case that was broken: a relaunch at a tier, still Automatic's.
        assert!(
            automatic_manages(true, "1080p-8000"),
            "a replacement Automatic itself started must keep being watched"
        );
        // The ordinary Automatic play.
        assert!(automatic_manages(false, "automatic"));
        // A deliberate one-off from the title's menu resolves to its own tier
        // and is NOT watched: the user picked this for this play.
        assert!(!automatic_manages(false, "1080p-8000"));
        // And a plain Original play is never watched.
        assert!(!automatic_manages(false, "original"));
    }

    fn step_request(session: &str, steps: u32) -> StepDownRequest {
        StepDownRequest {
            session_id: session.to_string(),
            position_ms: 61_000,
            reason: crate::automatic::StepDownReason::DropStorm,
            steps_taken: steps,
            current_quality: "automatic".to_string(),
        }
    }

    /// A verdict has to cross from a plain sampler thread to the async path
    /// that can start a play; this is the handoff.
    #[tokio::test]
    async fn a_verdict_reaches_the_dispatcher() {
        let queue = StepDownQueue::default();
        queue.request(step_request("s1", 0));
        let got = queue.next().await;
        assert_eq!(got.session_id, "s1");
        assert_eq!(got.position_ms, 61_000);
    }

    /// The waiter must be woken by a request that arrives while it is parked,
    /// not only by one already queued — otherwise a step-down lands whenever
    /// the NEXT one happens to arrive.
    #[tokio::test]
    async fn a_parked_dispatcher_is_woken_by_a_later_verdict() {
        let queue = std::sync::Arc::new(StepDownQueue::default());
        let writer = queue.clone();
        let handle = tokio::spawn(async move { queue.next().await });
        tokio::task::yield_now().await;
        writer.request(step_request("later", 1));
        let got = tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("the parked dispatcher must wake")
            .expect("join");
        assert_eq!(got.session_id, "later");
        assert_eq!(got.steps_taken, 1, "the step count must survive the handoff");
    }

    /// Two verdicts can only mean the second describes a play the first is
    /// already replacing, so the newer one wins and the older is dropped.
    #[tokio::test]
    async fn a_newer_verdict_replaces_an_unhandled_one() {
        let queue = StepDownQueue::default();
        queue.request(step_request("old", 0));
        queue.request(step_request("new", 1));
        let got = queue.next().await;
        assert_eq!(got.session_id, "new");
        // And nothing is left behind to fire a second relaunch.
        assert!(
            tokio::time::timeout(Duration::from_millis(200), queue.next())
                .await
                .is_err(),
            "the superseded verdict must not still be waiting"
        );
    }



    /// mpv's OSD is large and this is an explanation, not an announcement.
    #[test]
    fn the_step_down_notice_stays_short() {
        for tier in crate::source::QUALITY_TIERS {
            let notice = short_quality_notice(*tier);
            assert!(
                notice.chars().count() <= 12,
                "{notice:?} is too long for an OSD line"
            );
            assert!(notice.starts_with('↓'), "{notice:?} must read as a drop");
            // The bitrate is the whole point — it is what changed.
            assert!(
                notice.contains("Mbps") || notice.contains("kbps"),
                "{notice:?} must name the new bitrate"
            );
        }
    }

    fn transcode_slot() -> ActiveTranscodeSlot {
        std::sync::Arc::new(std::sync::Mutex::new(None))
    }

    /// The whole point of owning the record in `AppState`: exit kills mpv and
    /// returns, so the tracker tail that normally issues the DELETE may never
    /// run. The exit sweep must still find the session and stop it.
    #[tokio::test]
    async fn exit_sweep_stops_a_transcode_whose_end_callback_never_ran() {
        let slot = transcode_slot();
        let (source, stopped) = TranscodeTestSource::build();
        assert!(register_active_transcode(&slot, &source, "abc".to_string()).is_none());

        let record = take_any_active_transcode(&slot).expect("exit must find the live transcode");
        stop_transcode_record(record).await;

        assert_eq!(
            *stopped.lock().unwrap_or_else(|e| e.into_inner()),
            vec!["abc".to_string()],
            "the exit sweep must issue the teardown for the exact live session"
        );
    }

    /// A superseded play's tail runs after the replacement has registered. It
    /// must not tear down the encoder the user is now watching.
    #[tokio::test]
    async fn an_older_plays_tail_cannot_stop_a_newer_plays_transcode() {
        let slot = transcode_slot();
        let (source, _stopped) = TranscodeTestSource::build();
        register_active_transcode(&slot, &source, "old".to_string());
        register_active_transcode(&slot, &source, "new".to_string());

        assert!(
            take_active_transcode(&slot, "old").is_none(),
            "the old session is gone; its tail must claim nothing"
        );
        let survivor =
            take_active_transcode(&slot, "new").expect("the newer transcode must still be owned");
        assert_eq!(survivor.session, "new");
    }

    /// Registration is what stops the displaced encoder — the superseded tail
    /// races this and loses, so it cannot be relied on to do it.
    #[tokio::test]
    async fn superseding_a_play_hands_back_the_encoder_it_displaced() {
        let slot = transcode_slot();
        let (source, stopped) = TranscodeTestSource::build();
        register_active_transcode(&slot, &source, "first".to_string());

        let displaced = register_active_transcode(&slot, &source, "second".to_string())
            .expect("replacing a live transcode must hand back the old record");
        assert_eq!(displaced.session, "first");
        stop_transcode_record(displaced).await;

        assert_eq!(
            *stopped.lock().unwrap_or_else(|e| e.into_inner()),
            vec!["first".to_string()],
            "the displaced encoder must be the one stopped"
        );
    }

    /// Three separate paths may try to stop a session — the tracker tail, the
    /// launch-failure path, and the exit sweep. Claiming it must be exclusive
    /// so it is stopped exactly once and never stopped twice.
    #[tokio::test]
    async fn a_transcode_can_be_claimed_only_once() {
        let slot = transcode_slot();
        let (source, _stopped) = TranscodeTestSource::build();
        register_active_transcode(&slot, &source, "only".to_string());

        assert!(take_active_transcode(&slot, "only").is_some());
        assert!(
            take_active_transcode(&slot, "only").is_none(),
            "a second claimant must get nothing"
        );
        assert!(
            take_any_active_transcode(&slot).is_none(),
            "the exit sweep must not re-stop an already-torn-down session"
        );
    }

    /// The exit sweep blocks on this call, so an unreachable server must cost a
    /// bounded delay rather than a hung shutdown.
    #[tokio::test(start_paused = true)]
    async fn a_hanging_server_cannot_block_teardown_forever() {
        let stopped = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let source: std::sync::Arc<dyn crate::source::MediaSource> =
            std::sync::Arc::new(TranscodeTestSource {
                stopped: stopped.clone(),
                hang: true,
            });
        let slot = transcode_slot();
        register_active_transcode(&slot, &source, "wedged".to_string());
        let record = take_any_active_transcode(&slot).expect("registered");

        // Returns at all: without the deadline this future never completes.
        stop_transcode_record(record).await;

        assert!(
            stopped
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty(),
            "the hung provider never finished; the deadline is what returned"
        );
    }

    fn watch_backing(source_id: &str, rating_key: &str) -> BackingRef {
        BackingRef {
            source_id: source_id.to_string(),
            rating_key: rating_key.to_string(),
            parent_rating_key: None,
            grandparent_rating_key: None,
        }
    }

    #[tokio::test]
    async fn watched_state_fanout_deduplicates_runs_concurrently_and_keeps_partial_success() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let in_flight = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let max_in_flight = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut registry = crate::source::SourceRegistry::default();
        for (id, name, fail) in [("alpha", "Alpha", false), ("beta", "Beta", true)] {
            registry.upsert(std::sync::Arc::new(WatchTestSource {
                id,
                name,
                fail,
                calls: calls.clone(),
                in_flight: in_flight.clone(),
                max_in_flight: max_in_flight.clone(),
            }));
        }
        let registry = tokio::sync::Mutex::new(registry);
        let mut item = catalog_item("alpha:one", "movie", 0, false);
        item.source_id = "alpha".to_string();
        item.backing = Some(vec![
            watch_backing("alpha", "alpha:one"),
            watch_backing("alpha", "alpha:one"),
            watch_backing("beta", "beta:two"),
            watch_backing("removed", "removed:three"),
        ]);
        item.watch_key = Some("beta:two".to_string());

        let backings = watched_state_backings(&item);
        assert_eq!(
            backings
                .iter()
                .map(|backing| backing.rating_key.as_str())
                .collect::<Vec<_>>(),
            vec!["alpha:one", "beta:two", "removed:three"]
        );
        let prepared = prepare_watch_mutations(&registry, &backings).await;
        assert_eq!(prepared.targets.len(), 2, "removed sources are not targets");
        assert_eq!(prepared.failed_sources, 0);

        let result = execute_watch_mutations(prepared, true).await;
        assert_eq!(result.succeeded_sources, 1);
        assert_eq!(result.failed_sources, 1);
        assert_eq!(result.failed_source_names, vec!["Beta"]);
        assert!(!all_watch_mutations_failed(&result));
        assert!(
            max_in_flight.load(Ordering::SeqCst) >= 2,
            "independent backing writes must overlap"
        );
        let mut calls = calls
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        calls.sort();
        assert_eq!(
            calls,
            vec![("one".to_string(), true), ("two".to_string(), true)]
        );
        let public = serde_json::to_string(&result).unwrap();
        assert!(!public.contains("secret.invalid"));
        assert!(!public.contains("token"));
    }

    #[tokio::test]
    async fn watched_state_total_failure_is_the_only_rollback_outcome() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let in_flight = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let max_in_flight = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut registry = crate::source::SourceRegistry::default();
        registry.upsert(std::sync::Arc::new(WatchTestSource {
            id: "down",
            name: "Down",
            fail: true,
            calls,
            in_flight,
            max_in_flight,
        }));
        let registry = tokio::sync::Mutex::new(registry);
        let prepared =
            prepare_watch_mutations(&registry, &[watch_backing("down", "down:item")]).await;
        let result = execute_watch_mutations(prepared, false).await;
        assert!(all_watch_mutations_failed(&result));
        assert_eq!(result.succeeded_sources, 0);
        assert_eq!(result.failed_sources, 1);
        assert_eq!(result.failed_source_names, vec!["Down"]);
        let safe_error = total_watch_failure_message(&result);
        assert!(safe_error.contains("Down"));
        assert!(!safe_error.contains("secret.invalid"));
        assert!(!safe_error.contains("token"));
    }

    fn pending_choice(
        request_id: &str,
        created_at: Instant,
        replace_session: Option<&str>,
    ) -> PendingPlaybackChoice {
        PendingPlaybackChoice {
            request: PlaybackSourceChoiceRequestDto {
                request_id: request_id.to_string(),
                title: "Title".to_string(),
                choices: vec![PlaybackSourceChoiceDto {
                    source_id: "source-a".to_string(),
                    source_name: "Source A".to_string(),
                    locality: "lan".to_string(),
                    quality_label: "1920×1080 · SDR".to_string(),
                }],
            },
            created_at,
            item: catalog_item("source-a:item", "movie", 0, false),
            start_from_beginning: false,
            session_id: format!("future-{request_id}"),
            playlist: None,
            replace_session: replace_session.map(str::to_string),
            run_waiting: replace_session.is_some(),
            run_kind: Some(PlaybackRunKind::Series),
        }
    }

    #[test]
    fn playback_choice_requests_are_bounded_expiring_and_single_use() {
        let now = Instant::now();
        let mut requests = PlaybackChoiceRequests::default();
        for index in 0..=MAX_PLAYBACK_CHOICES {
            requests.insert_at(
                pending_choice(&format!("request-{index}"), now, None),
                now,
            );
        }
        assert_eq!(requests.entries.len(), MAX_PLAYBACK_CHOICES);
        assert!(requests.request_at("request-0", now).is_none());
        assert!(requests.request_at("request-16", now).is_some());
        assert!(requests.take_at("request-16", now).is_some());
        assert!(requests.take_at("request-16", now).is_none());

        requests.insert_at(pending_choice("expired", now, None), now);
        assert!(requests
            .request_at("expired", now + PLAYBACK_CHOICE_TTL + Duration::from_millis(1))
            .is_none());
    }

    #[test]
    fn playback_choice_cancellation_is_scoped_to_the_exact_run() {
        let now = Instant::now();
        let mut requests = PlaybackChoiceRequests::default();
        requests.insert_at(pending_choice("old", now, Some("old-session")), now);
        requests.insert_at(pending_choice("new", now, Some("new-session")), now);
        requests.clear_for_session("old-session");
        assert!(requests.request_at("old", now).is_none());
        assert!(requests.request_at("new", now).is_some());
    }

    #[test]
    fn ask_choices_group_by_source_and_show_that_sources_best_version() {
        let candidates = vec![
            crate::selection::PlaybackCandidate {
                source_id: "source-a".to_string(),
                version_id: "1080-hdr".to_string(),
                width: 1920,
                height: 1080,
                hdr: true,
                bitrate: 20,
                direct_play_rank: 0,
                locality: crate::locality::EndpointLocality::Lan,
            },
            crate::selection::PlaybackCandidate {
                source_id: "source-a".to_string(),
                version_id: "4k-sdr".to_string(),
                width: 3840,
                height: 2160,
                hdr: false,
                bitrate: 80,
                direct_play_rank: 0,
                locality: crate::locality::EndpointLocality::Lan,
            },
            crate::selection::PlaybackCandidate {
                source_id: "source-b".to_string(),
                version_id: "720".to_string(),
                width: 1280,
                height: 720,
                hdr: false,
                bitrate: 8,
                direct_play_rank: 0,
                locality: crate::locality::EndpointLocality::Internet,
            },
        ];
        let version = |source_id: &str, source_name: &str| PlaybackVersion {
            source_id: source_id.to_string(),
            source_name: source_name.to_string(),
            item_key: format!("{source_id}:item"),
            version_id: "opaque".to_string(),
            width: 0,
            height: 0,
            hdr: false,
            bitrate: 0,
            direct_play_rank: 0,
            endpoint: url::Url::parse("https://example.test").unwrap(),
            provider_verified_local: false,
        };
        let choices = playback_source_choices(
            &candidates,
            &[
                version("source-a", "Alpha"),
                version("source-b", "Beta"),
            ],
        );
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].source_name, "Alpha");
        assert_eq!(choices[0].quality_label, "3840×2160 · SDR");
        assert_eq!(choices[0].locality, "lan");
        assert_eq!(choices[1].quality_label, "1280×720 · SDR");
        let public = serde_json::to_string(&choices).unwrap();
        assert!(!public.contains("version_id"));
        assert!(!public.contains("endpoint"));
    }

    #[test]
    fn ask_affinity_exists_only_for_the_current_explicit_or_existing_run() {
        assert_eq!(
            next_playback_affinity(
                true,
                Some(PlaybackRunKind::Series),
                None,
                None,
                "source-a",
            ),
            None,
            "a one-source item must not suppress a later first duplicate prompt"
        );
        assert_eq!(
            next_playback_affinity(
                true,
                Some(PlaybackRunKind::Series),
                Some("source-a"),
                None,
                "source-a",
            )
            .as_deref(),
            Some("source-a")
        );
        assert_eq!(
            next_playback_affinity(
                true,
                Some(PlaybackRunKind::VelaPlaylist),
                None,
                Some("offline"),
                "source-b",
            )
            .as_deref(),
            Some("source-b"),
            "a lone reachable fallback becomes the run's new affinity"
        );
        assert_eq!(
            next_playback_affinity(true, None, Some("source-a"), None, "source-a"),
            None,
            "standalone Ask choices never persist in memory"
        );
        assert_eq!(
            next_playback_affinity(
                false,
                Some(PlaybackRunKind::Series),
                Some("source-a"),
                Some("source-a"),
                "source-a",
            ),
            None,
            "automatic policies do not inherit Ask affinity"
        );
    }

    #[test]
    fn ask_source_decision_prompts_only_when_the_run_has_multiple_alternatives() {
        let candidate = |source_id: &str| crate::selection::PlaybackCandidate {
            source_id: source_id.to_string(),
            version_id: format!("{source_id}-version"),
            width: 1920,
            height: 1080,
            hdr: false,
            bitrate: 10,
            direct_play_rank: 0,
            locality: crate::locality::EndpointLocality::Lan,
        };
        let duplicate = vec![candidate("source-a"), candidate("source-b")];
        assert_eq!(
            ask_source_decision(&duplicate, None),
            AskSourceDecision::Prompt,
            "the first duplicate in a run must ask"
        );
        assert_eq!(
            ask_source_decision(&duplicate, Some("source-a")),
            AskSourceDecision::UseSource("source-a".to_string()),
            "a reachable run affinity must be reused"
        );
        assert_eq!(
            ask_source_decision(&[candidate("source-b")], Some("offline")),
            AskSourceDecision::UseSource("source-b".to_string()),
            "one reachable fallback must be selected directly"
        );
        assert_eq!(
            ask_source_decision(
                &[candidate("source-b"), candidate("source-c")],
                Some("offline"),
            ),
            AskSourceDecision::Prompt,
            "multiple fallbacks must replace the affinity through a new prompt"
        );
    }

    fn episode_context(
        item: &str,
        season: &str,
        episode_index: u32,
        season_index: u32,
    ) -> EpisodeContext {
        EpisodeContext {
            item_key: item.to_string(),
            season_key: Some(season.to_string()),
            show_key: Some("test:show".to_string()),
            episode_index: Some(episode_index),
            season_index: Some(season_index),
        }
    }

    #[test]
    fn playback_start_mode_honors_resume_authority_and_forced_beginning() {
        assert_eq!(playback_start_ms(false, 7_000, 3_000), 7_000);
        assert_eq!(playback_start_ms(false, 0, 3_000), 3_000);
        assert_eq!(playback_start_ms(true, 7_000, 3_000), 0);
        assert_eq!(playback_start_ms(true, 0, 3_000), 0);
    }

    #[test]
    fn successful_play_side_effect_runs_only_for_a_completed_launch() {
        let mut calls = 0;
        assert_eq!(after_successful_play(Ok(7_u8), || calls += 1), Ok(7));
        assert_eq!(calls, 1);

        assert_eq!(
            after_successful_play(Err::<u8, _>("spawn failed".into()), || calls += 1),
            Err("spawn failed".into())
        );
        assert_eq!(calls, 1, "a failed launch must not run the side effect");
    }

    /// A record of a play that left its window fullscreen, not maximized, on
    /// DP-1.
    fn observed_window_session(
        session_id: &str,
        player: crate::player::PlayerKind,
    ) -> PlaybackWindowSession {
        let observation = playback::WindowStateObservation::default();
        observation.apply_ipc_event(&serde_json::json!({
            "event": "property-change",
            "name": "fullscreen",
            "data": true
        }));
        observation.apply_ipc_event(&serde_json::json!({
            "event": "property-change",
            "name": "window-maximized",
            "data": false
        }));
        observation.apply_ipc_event(&serde_json::json!({
            "event": "property-change",
            "name": "display-names",
            "data": ["DP-1"]
        }));
        PlaybackWindowSession {
            session_id: session_id.to_string(),
            player,
            observation,
        }
    }

    /// The record after these plays started, in this order.
    fn published<const N: usize>(started: [PlaybackWindowSession; N]) -> PlaybackWindowRecord {
        let mut record = PlaybackWindowRecord::default();
        for play in started {
            record.publish(play);
        }
        record
    }

    /// A play in mpv's own window that left it windowed, not maximized, on
    /// HDMI-1.
    fn windowed_session(session_id: &str) -> PlaybackWindowSession {
        let observation = playback::WindowStateObservation::default();
        for (name, data) in [
            ("fullscreen", serde_json::json!(false)),
            ("window-maximized", serde_json::json!(false)),
            ("display-names", serde_json::json!(["HDMI-1"])),
        ] {
            observation.apply_ipc_event(&serde_json::json!({
                "event": "property-change",
                "name": name,
                "data": data
            }));
        }
        PlaybackWindowSession {
            session_id: session_id.to_string(),
            player: crate::player::PlayerKind::External,
            observation,
        }
    }

    #[test]
    fn an_embedded_play_does_not_make_the_setting_apply_again() {
        // Review finding pw-6, the reviewer's sequence: the setting says
        // "Full screen" for the first window of a run; the first external
        // play is left windowed; an embedded play follows; the next external
        // play opens windowed, as the first external play left its window.
        // Published the way the launch path publishes.
        let full_screen = playback::PlaybackWindowState {
            fullscreen: Some(true),
            ..Default::default()
        };
        let slot = std::sync::Mutex::new(PlaybackWindowRecord::default());
        assert_eq!(
            opening_window(&slot.lock().unwrap(), full_screen),
            full_screen,
            "the first external window of a run follows the setting"
        );
        assert_eq!(external_screen(&slot.lock().unwrap(), None).as_deref(), Some(VELAS));
        publish_started_play(Ok(()), &slot, windowed_session("external"), || {}).unwrap();
        let embedded = observed_window_session("embedded", crate::player::PlayerKind::Embedded);
        publish_started_play(Ok(()), &slot, embedded, || {}).unwrap();
        let record = slot.lock().unwrap();
        assert_eq!(
            (opening_window(&record, full_screen), external_screen(&record, None)),
            (
                playback::PlaybackWindowState {
                    fullscreen: Some(false),
                    maximized: Some(false),
                    windowed_size: None,
                },
                Some("HDMI-1".to_string())
            ),
            "an embedded play in between must not erase the last external window"
        );
        // The latest play is the embedded one; the window the external play
        // left is still the one an end or an exit saves for the next run
        // (this assertion said None before; the attack on pw-6 showed that
        // this run and the next then disagree).
        assert_eq!(record.latest().unwrap().session_id, "embedded");
        assert_eq!(
            window_to_remember(&record, "external").map(|(_, window, screen)| (window, screen)),
            Some((
                opening_window(&record, Default::default()),
                external_screen(&record, None)
            ))
        );
        assert_eq!(window_to_remember(&record, "embedded"), None);
    }

    #[test]
    fn an_external_plays_late_end_after_an_embedded_play_saves_its_window() {
        // Review finding pw-6, the attack's sequence: an external play is
        // left windowed on HDMI-1; an embedded play starts before the
        // external play's end has run. The next mpv window of this run opens
        // as the external play left it, and so must the next run's first.
        let settings = HeldSettings::default();
        let slot = std::sync::Mutex::new(PlaybackWindowRecord::default());
        publish_started_play(Ok(()), &slot, windowed_session("external"), || {}).unwrap();
        let embedded = observed_window_session("embedded", crate::player::PlayerKind::Embedded);
        publish_started_play(Ok(()), &slot, embedded, || {}).unwrap();
        let in_this_run = external_screen(&slot.lock().unwrap(), None);
        assert_eq!(in_this_run.as_deref(), Some("HDMI-1"));

        // The embedded play's end saves nothing.
        write_play_end(|change| settings.update(change), &slot, "embedded", |_| {}).unwrap();
        assert_eq!(settings.window(), None);
        // The external play's late end saves its window.
        write_play_end(|change| settings.update(change), &slot, "external", |_| {}).unwrap();
        let saved = Some(config::MpvWindow {
            fullscreen: Some(false),
            maximized: Some(false),
            screen: Some("HDMI-1".to_string()),
            ..Default::default()
        });
        assert_eq!(settings.window(), saved, "the next run opens as this run would");

        // Quitting before that end has run saves the same window.
        let settings = HeldSettings::default();
        remember_window_on_exit_with(&slot, || settings.read(), |change| settings.update(change));
        assert_eq!(settings.window(), saved, "quitting saves it too");

        // A newer external play takes over: the older one's end saves nothing.
        let settings = HeldSettings::default();
        let newer = observed_window_session("newer", crate::player::PlayerKind::External);
        publish_started_play(Ok(()), &slot, newer, || {}).unwrap();
        write_play_end(|change| settings.update(change), &slot, "external", |_| {}).unwrap();
        assert_eq!(settings.window(), None);
    }

    #[test]
    fn a_manual_play_inherits_the_last_observed_window_state() {
        // Nothing names the session the next play replaces: a manual play
        // and an automatic successor read the same record.
        let current = observed_window_session("last", crate::player::PlayerKind::External);
        assert_eq!(
            inherited_window_state(&published([current.clone()])),
            playback::PlaybackWindowState {
                fullscreen: Some(true),
                maximized: Some(false),
                windowed_size: None,
            }
        );
        assert_eq!(
            external_screen(&published([current]), None).as_deref(),
            Some("DP-1")
        );
    }

    // What these tests said of `inherited_screen_name` (no screen inherited,
    // so the launch asked for the screen holding Vela's window) they now say
    // of `screen_for_play`, which names that screen at once: `VELAS`.

    #[test]
    fn nothing_published_inherits_nothing() {
        assert_eq!(
            inherited_window_state(&PlaybackWindowRecord::default()),
            playback::PlaybackWindowState::default()
        );
        assert_eq!(
            external_screen(&PlaybackWindowRecord::default(), None).as_deref(),
            Some(VELAS)
        );
        // A play opened without known state that has reported nothing leaves
        // both unknown, so the configured options still decide.
        let silent = PlaybackWindowSession {
            session_id: "silent".to_string(),
            player: crate::player::PlayerKind::External,
            observation: playback::WindowStateObservation::default(),
        };
        assert_eq!(
            inherited_window_state(&published([silent.clone()])),
            playback::PlaybackWindowState::default()
        );
        assert_eq!(external_screen(&published([silent]), None).as_deref(), Some(VELAS));
    }

    #[test]
    fn the_next_play_stays_fullscreen_when_the_previous_reader_never_connected() {
        let slot = std::sync::Mutex::new(PlaybackWindowRecord::default());
        let cfg = config::AppConfig {
            mpv_window_mode: Some("fullscreen".to_string()),
            ..Default::default()
        };
        let opened = opening_window(
            &slot.lock().unwrap(),
            config::first_window_of_run(&cfg).unwrap().0,
        );
        assert_eq!(opened.fullscreen, Some(true));
        publish_started_play(
            Ok(()),
            &slot,
            PlaybackWindowSession {
                session_id: "never-connected".to_string(),
                player: crate::player::PlayerKind::External,
                observation: playback::WindowStateObservation::opened_at(opened),
            },
            || {},
        ).unwrap();

        // No IPC events at all. A contrary first-window setting must not
        // disguise whether this run actually handed the fullscreen on. The
        // play reported no screen either, so the next one is decided for the
        // screen holding Vela's window, not for the setting's.
        let next = opens(&slot.lock().unwrap(), stored_first_window());
        assert_eq!(
            next, (opened, Some(VELAS.to_string())),
            "the next play must inherit fullscreen even when the prior reader never connected"
        );
    }

    // A never-connected play can set either flag, both, or neither. Older
    // settings are deliberately contrary; unobserved fields must survive.
    fn never_connected_window_cases() -> [(playback::PlaybackWindowState, config::MpvWindow); 4] {
        [
            (Some(true), Some(false), Some(true), Some(false)),
            (Some(true), None, Some(true), Some(true)),
            (None, Some(false), Some(false), Some(false)),
            (None, None, Some(false), Some(true)),
        ].map(|(fullscreen, maximized, saved_fullscreen, saved_maximized)| (
            playback::PlaybackWindowState {
                fullscreen,
                maximized,
                windowed_size: None,
            },
            config::MpvWindow {
                fullscreen: saved_fullscreen,
                maximized: saved_maximized,
                screen: Some("previous-screen".to_string()),
                width: Some(1024),
                height: Some(576),
            },
        ))
    }

    fn settings_before_never_connected_play() -> HeldSettings {
        HeldSettings(std::sync::Mutex::new(config::AppConfig {
            mpv_window: Some(config::MpvWindow {
                fullscreen: Some(false),
                maximized: Some(true),
                screen: Some("previous-screen".to_string()),
                width: Some(1024),
                height: Some(576),
            }),
            ..Default::default()
        }))
    }

    #[test]
    fn a_never_connected_plays_end_saves_its_opening_flags() {
        for (opened, expected) in never_connected_window_cases() {
            let settings = settings_before_never_connected_play();
            let slot = std::sync::Mutex::new(PlaybackWindowRecord::default());
            publish_started_play(
                Ok(()),
                &slot,
                PlaybackWindowSession {
                    session_id: "never-connected".to_string(),
                    player: crate::player::PlayerKind::External,
                    observation: playback::WindowStateObservation::opened_at(opened),
                },
                || {},
            ).unwrap();
            write_play_end(
                |change| settings.update(change), &slot, "never-connected", |_| {},
            ).unwrap();
            assert_eq!(
                settings.window(), Some(expected),
                "the play's end must save opening flags and keep fields it never knew: {opened:?}"
            );
        }
    }

    #[test]
    fn quitting_saves_a_never_connected_plays_opening_flags() {
        for (opened, expected) in never_connected_window_cases() {
            let settings = settings_before_never_connected_play();
            let slot = std::sync::Mutex::new(PlaybackWindowRecord::default());
            publish_started_play(
                Ok(()),
                &slot,
                PlaybackWindowSession {
                    session_id: "never-connected".to_string(),
                    player: crate::player::PlayerKind::External,
                    observation: playback::WindowStateObservation::opened_at(opened),
                },
                || {},
            ).unwrap();
            // Its end has not run. Use the real exit rule with in-memory
            // settings, as the existing exit tests do.
            remember_window_on_exit_with(&slot, || settings.read(), |change| settings.update(change));
            assert_eq!(
                settings.window(), Some(expected),
                "Vela's exit must save opening flags and keep fields it never knew: {opened:?}"
            );
            remember_window_on_exit_with(&slot, || settings.read(), |_| {
                panic!("quitting again must not rewrite the same opening state")
            });
        }
    }

    #[test]
    fn an_embedded_play_leaves_no_window_state_to_inherit() {
        // The embedded player has no window of its own: what its mpv reports
        // must not decide how the next mpv window opens.
        let embedded = observed_window_session("embedded", crate::player::PlayerKind::Embedded);
        assert_eq!(
            inherited_window_state(&published([embedded.clone()])),
            playback::PlaybackWindowState::default()
        );
        assert_eq!(external_screen(&published([embedded]), None).as_deref(), Some(VELAS));
    }

    /// The name of the screen holding Vela's window in these tests.
    const VELAS: &str = "VELAS-SCREEN";

    /// Screens as seen when the connected outputs cannot be listed: every
    /// name is taken as it is.
    fn unlisted_screens() -> display::Screens {
        display::Screens {
            velas: Some(VELAS.to_string()),
            ..Default::default()
        }
    }

    /// The screen a play in mpv's own window is decided to be shown on, the
    /// connected outputs unlisted, `saved` the screen the setting saved for
    /// the first window of a run.
    fn external_screen(record: &PlaybackWindowRecord, saved: Option<&str>) -> Option<String> {
        screen_for_play(
            record,
            None,
            crate::player::PlayerKind::External,
            saved,
            &unlisted_screens(),
        )
        .name
    }

    /// What the player window setting gives the first play of a run: here a
    /// stored window that is NOT fullscreen, on another screen.
    fn stored_first_window() -> config::OpeningWindow {
        (
            playback::PlaybackWindowState {
                fullscreen: Some(false),
                maximized: Some(true),
                windowed_size: Some((800, 450)),
            },
            Some("HDMI-1".to_string()),
        )
    }

    /// `opening_window` and `screen_for_play` together, as the play path
    /// uses them: how the mpv window opens, and where.
    fn opens(record: &PlaybackWindowRecord, first_of_run: config::OpeningWindow) -> config::OpeningWindow {
        (
            opening_window(record, first_of_run.0),
            external_screen(record, first_of_run.1.as_deref()),
        )
    }

    #[test]
    fn what_this_run_observed_wins_over_the_stored_window() {
        let current = observed_window_session("last", crate::player::PlayerKind::External);
        assert_eq!(
            opens(&published([current]), stored_first_window()),
            (
                playback::PlaybackWindowState {
                    fullscreen: Some(true),
                    maximized: Some(false),
                    windowed_size: None,
                },
                Some("DP-1".to_string())
            )
        );
        // Even a play of this run that reported nothing wins: the setting
        // decides only the first window of a run.
        let silent = PlaybackWindowSession {
            session_id: "silent".to_string(),
            player: crate::player::PlayerKind::External,
            observation: playback::WindowStateObservation::default(),
        };
        assert_eq!(
            opens(&published([silent]), stored_first_window()),
            (playback::PlaybackWindowState::default(), Some(VELAS.to_string()))
        );
    }

    #[test]
    fn the_first_window_of_a_run_comes_from_the_setting() {
        assert_eq!(
            opens(&PlaybackWindowRecord::default(), stored_first_window()),
            stored_first_window()
        );
        // An embedded play opened no mpv window, so the next external play is
        // still the first window of the run.
        let embedded = observed_window_session("embedded", crate::player::PlayerKind::Embedded);
        assert_eq!(
            opens(&published([embedded]), stored_first_window()),
            stored_first_window()
        );
    }

    #[test]
    fn only_the_latest_play_hands_its_window_over_when_it_ends() {
        let latest = observed_window_session("latest", crate::player::PlayerKind::External);
        assert_eq!(
            window_to_remember(&published([latest.clone()]), "latest"),
            Some((
                crate::player::PlayerKind::External,
                playback::PlaybackWindowState {
                    fullscreen: Some(true),
                    maximized: Some(false),
                    windowed_size: None,
                },
                Some("DP-1".to_string())
            ))
        );
        // A play whose end arrives after a newer play started.
        assert_eq!(window_to_remember(&published([latest]), "older"), None);
        assert_eq!(window_to_remember(&PlaybackWindowRecord::default(), "latest"), None);
        // An embedded play has no window of its own to hand over. (This
        // assertion handed over its player for the settings to refuse; the
        // record now hands over only the last external play's window, review
        // finding pw-6, and the settings still refuse any other player.)
        let embedded = observed_window_session("embedded", crate::player::PlayerKind::Embedded);
        assert_eq!(window_to_remember(&published([embedded]), "embedded"), None);
    }

    #[test]
    fn quitting_writes_the_window_only_when_the_stored_one_changes() {
        let latest = std::sync::Mutex::new(published([observed_window_session(
            "latest",
            crate::player::PlayerKind::External,
        )]));
        // What quitting writes, when it writes: the settings it read, changed.
        let quit_with = |load: std::io::Result<config::AppConfig>| {
            let read = load.as_ref().ok().cloned();
            let mut stored = None;
            remember_window_on_exit_with(
                &latest,
                || load,
                |change| {
                    let mut cfg = read.expect("a write follows only a read");
                    change(&mut cfg)?;
                    stored = Some(cfg);
                    Ok(())
                },
            );
            stored
        };
        // Nothing stored yet: quitting stores the latest play's window.
        let cfg = quit_with(Ok(config::AppConfig::default()))
            .expect("quitting stores a window not yet stored");
        assert_eq!(
            cfg.mpv_window,
            Some(config::MpvWindow {
                fullscreen: Some(true),
                maximized: Some(false),
                screen: Some("DP-1".to_string()),
                ..Default::default()
            })
        );
        // That play's end (or an earlier quit) already stored it: no write.
        assert!(quit_with(Ok(cfg)).is_none());
        // Settings that cannot be read are left alone.
        assert!(quit_with(Err(std::io::Error::other("unreadable"))).is_none());
    }

    #[test]
    fn quitting_waits_for_the_window_hand_over_only_so_long() {
        // Review finding pw-4: another Vela holds the settings lock. Quitting
        // returns once the limit has passed; the hand-over goes on waiting,
        // and writes once the lock is free. Real settings files, in a folder
        // of the test's own.
        let dir = std::env::temp_dir().join(format!("vela-exit-window-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let lock_path = dir.join("config.lock");
        let held = crate::storage::open_private_lock(&lock_path).unwrap();
        held.lock().unwrap();

        let record = std::sync::Arc::new(std::sync::Mutex::new(published([
            observed_window_session("latest", crate::player::PlayerKind::External),
        ])));
        let (wrote, written) = std::sync::mpsc::channel();
        let (returned, quit) = std::sync::mpsc::channel();
        let limit = Duration::from_millis(200);
        {
            let (path, lock_path) = (path.clone(), lock_path.clone());
            std::thread::spawn(move || {
                let started = Instant::now();
                let finished = hand_over_within(limit, move || {
                    remember_window_on_exit_with(
                        &record,
                        || Ok(config::AppConfig::default()),
                        |change| config::update_at(&path, &lock_path, change),
                    );
                    let _ = wrote.send(());
                });
                let _ = returned.send((finished, started.elapsed()));
            });
        }
        let (finished, waited) = quit
            .recv_timeout(Duration::from_secs(5))
            .expect("quitting must not wait for a settings lock somebody else holds");
        assert!(!finished, "the hand-over cannot have finished while the lock is held");
        assert!(waited >= limit && waited < Duration::from_secs(2), "waited {waited:?}");
        assert!(written.try_recv().is_err());

        held.unlock().unwrap();
        written
            .recv_timeout(Duration::from_secs(10))
            .expect("the hand-over still writes once the lock is free");
        let saved: config::AppConfig = crate::storage::load_json(&path).unwrap();
        assert_eq!(saved.mpv_window.and_then(|window| window.fullscreen), Some(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hand_over_that_finishes_in_time_is_waited_for() {
        assert!(playback::with_test_watchdog(
            Duration::from_secs(5),
            "the completed hand-over",
            || { hand_over_within(Duration::from_secs(10), || {}) }
        ));
    }

    /// An external play opened windowed, its observation shared with the
    /// record as the launch shares it.
    fn windowed_play_in_record(
        session_id: &str,
        player: crate::player::PlayerKind,
    ) -> (
        playback::WindowStateObservation,
        std::sync::Arc<std::sync::Mutex<PlaybackWindowRecord>>,
    ) {
        let observation = playback::WindowStateObservation::opened_at(playback::PlaybackWindowState {
            fullscreen: Some(false),
            maximized: Some(false),
            windowed_size: None,
        });
        let record = std::sync::Arc::new(std::sync::Mutex::new(published([PlaybackWindowSession {
            session_id: session_id.to_string(),
            player,
            observation: observation.clone(),
        }])));
        (observation, record)
    }

    /// The exit's hand-over with settings held in memory.
    fn quit_into(
        settings: &std::sync::Arc<HeldSettings>,
        record: std::sync::Arc<std::sync::Mutex<PlaybackWindowRecord>>,
        limit: Duration,
        reader_limit: Duration,
    ) -> (bool, Duration) {
        let (read, write) = (settings.clone(), settings.clone());
        // Every caller expects at most the two-second hand-over limit (or
        // an immediate return). Keep the five-second watchdog independent
        // of that limit, and measure only the operation on its own thread.
        playback::with_test_watchdog(
            Duration::from_secs(5),
            "the exit window hand-over",
            move || {
                let started = Instant::now();
                let finished = hand_over_window_on_exit(
                    record,
                    limit,
                    reader_limit,
                    move || read.read(),
                    move |change| write.update(change),
                );
                (finished, started.elapsed())
            },
        )
    }

    #[test]
    fn quitting_waits_for_a_reader_still_applying_what_mpv_sent() {
        // Review finding pw-8, the reviewer's probe: the play's reader has
        // received mpv's fullscreen=true and applies it only after a delay
        // shorter than the limit. Quitting must save fullscreen.
        let (observation, record) = windowed_play_in_record("play", crate::player::PlayerKind::External);
        let reading = observation.reader_started();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(EXIT_READER_DRAIN_LIMIT / 5);
            observation.apply_ipc_event(&serde_json::json!({
                "event": "property-change",
                "name": "fullscreen",
                "data": true
            }));
            drop(reading);
        });
        let settings = std::sync::Arc::new(HeldSettings::default());
        let (finished, _) = quit_into(&settings, record, EXIT_WINDOW_HANDOVER_LIMIT, EXIT_READER_DRAIN_LIMIT);
        reader.join().unwrap();
        assert!(finished);
        assert_eq!(
            settings.window().and_then(|window| window.fullscreen),
            Some(true),
            "quitting must save the change the reader had received"
        );
    }

    #[test]
    fn quitting_hands_over_what_is_known_when_the_reader_never_finishes() {
        let (observation, record) = windowed_play_in_record("play", crate::player::PlayerKind::External);
        let reading = observation.reader_started();
        let settings = std::sync::Arc::new(HeldSettings::default());
        let (finished, waited) = quit_into(&settings, record, EXIT_WINDOW_HANDOVER_LIMIT, EXIT_READER_DRAIN_LIMIT);
        assert!(finished, "the hand-over finishes once the reader's limit has passed");
        assert!(
            waited >= EXIT_READER_DRAIN_LIMIT && waited < EXIT_WINDOW_HANDOVER_LIMIT,
            "waited {waited:?}"
        );
        assert_eq!(
            settings.window().and_then(|window| window.fullscreen),
            Some(false),
            "what is known is saved"
        );
        drop(reading);
    }

    #[test]
    fn quitting_waits_at_most_the_hand_over_limit_in_all() {
        // Review finding pw-4's limit holds with the reader's wait inside it:
        // a reader that never finishes and a settings write that never ends.
        let (observation, record) =
            windowed_play_in_record("play", crate::player::PlayerKind::External);
        let reading = observation.reader_started();
        let (_release, stuck) = std::sync::mpsc::channel::<()>();
        let limit = EXIT_WINDOW_HANDOVER_LIMIT;
        let (finished, waited) = playback::with_test_watchdog(
            Duration::from_secs(5),
            "the exit hand-over with a stuck settings write",
            move || {
                let started = Instant::now();
                let finished = hand_over_window_on_exit(
                    record,
                    limit,
                    EXIT_READER_DRAIN_LIMIT,
                    || Ok(config::AppConfig::default()),
                    move |_| {
                        let _ = stuck.recv();
                        Ok(())
                    },
                );
                (finished, started.elapsed())
            },
        );
        assert!(!finished, "the write cannot have finished");
        assert!(
            waited >= limit && waited < limit + Duration::from_millis(300),
            "quitting waited {waited:?}, more than the hand-over's limit"
        );
        drop(reading);
    }

    #[test]
    fn quitting_twice_waits_for_a_reader_that_never_finishes_only_once() {
        // The exit handler runs on tauri's ExitRequested and again on its
        // Exit. A reader still running after the first hand-over (its mpv
        // started under another process that the kill ended instead) must
        // not add a second limit to the exit.
        let (observation, record) = windowed_play_in_record("play", crate::player::PlayerKind::External);
        let reading = observation.reader_started();
        let settings = std::sync::Arc::new(HeldSettings::default());
        let (finished, first) =
            quit_into(&settings, record.clone(), EXIT_WINDOW_HANDOVER_LIMIT, EXIT_READER_DRAIN_LIMIT);
        assert!(finished && first >= EXIT_READER_DRAIN_LIMIT, "the first waited {first:?}");
        let (finished, second) =
            quit_into(&settings, record, EXIT_WINDOW_HANDOVER_LIMIT, EXIT_READER_DRAIN_LIMIT);
        assert!(finished);
        assert!(
            second < EXIT_READER_DRAIN_LIMIT / 2,
            "the second hand-over waited {second:?} for a reader the first gave up on"
        );
        assert_eq!(settings.window().and_then(|window| window.fullscreen), Some(false));
        drop(reading);
    }

    #[test]
    fn quitting_leaves_the_record_free_while_it_waits_for_the_reader() {
        // The record's lock is taken only to find the play: an end callback
        // writing during the exit's wait is not held up by it.
        let (observation, record) =
            windowed_play_in_record("play", crate::player::PlayerKind::External);
        let reading = observation.reader_started();
        let waiting = {
            let record = record.clone();
            std::thread::spawn(move || wait_for_last_external_reader(&record, Duration::from_secs(3)))
        };
        std::thread::sleep(Duration::from_millis(300));
        assert!(!waiting.is_finished(), "the wait is still going on");
        assert!(
            record.try_lock().is_ok(),
            "the record must be free while quitting waits for the reader"
        );
        drop(reading);
        assert_eq!(
            playback::with_test_watchdog(
                Duration::from_secs(5),
                "the reader wait after releasing the record",
                move || { waiting.join().unwrap() }
            ),
            playback::ReaderWait::FinishedWithin
        );
    }

    fn last_reader_wait_in_test(
        record: &std::sync::Arc<std::sync::Mutex<PlaybackWindowRecord>>,
        limit: Duration,
    ) -> playback::ReaderWait {
        let record = record.clone();
        playback::with_test_watchdog(
            Duration::from_secs(5),
            "the last external reader's wait",
            move || wait_for_last_external_reader(&record, limit),
        )
    }

    #[test]
    fn quitting_does_not_wait_for_a_reader_that_has_finished() {
        let (observation, record) = windowed_play_in_record("play", crate::player::PlayerKind::External);
        drop(observation.reader_started());
        assert_eq!(
            last_reader_wait_in_test(&record, Duration::from_secs(10)),
            playback::ReaderWait::AlreadyFinished
        );
        let settings = std::sync::Arc::new(HeldSettings::default());
        let (finished, waited) =
            quit_into(&settings, record, Duration::from_secs(20), Duration::from_secs(10));
        assert!(finished);
        assert!(waited < Duration::from_secs(1), "quitting waited {waited:?} for a finished reader");
        assert_eq!(settings.window().and_then(|window| window.fullscreen), Some(false));
    }

    #[test]
    fn quitting_does_not_wait_without_a_play_in_mpvs_own_window() {
        // No play at all.
        let empty = std::sync::Arc::new(std::sync::Mutex::new(PlaybackWindowRecord::default()));
        assert_eq!(
            last_reader_wait_in_test(&empty, Duration::from_secs(10)),
            playback::ReaderWait::NoReader
        );
        let settings = std::sync::Arc::new(HeldSettings::default());
        let (finished, waited) =
            quit_into(&settings, empty, Duration::from_secs(20), Duration::from_secs(10));
        assert!(finished && waited < Duration::from_secs(1), "waited {waited:?}");
        assert_eq!(settings.window(), None);

        // Only an embedded play, its reader still running: not waited for.
        let (observation, record) = windowed_play_in_record("embedded", crate::player::PlayerKind::Embedded);
        let reading = observation.reader_started();
        assert_eq!(
            last_reader_wait_in_test(&record, Duration::from_secs(10)),
            playback::ReaderWait::NoReader
        );
        let (finished, waited) =
            quit_into(&settings, record, Duration::from_secs(20), Duration::from_secs(10));
        assert!(finished && waited < Duration::from_secs(1), "waited {waited:?}");
        drop(reading);
    }

    /// Settings held in memory and changed one change at a time, as
    /// `config::update` changes the file under its lock.
    #[derive(Default)]
    struct HeldSettings(std::sync::Mutex<config::AppConfig>);

    impl HeldSettings {
        fn read(&self) -> std::io::Result<config::AppConfig> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn update(&self, change: SettingsChange<'_>) -> Result<(), String> {
            change(&mut self.0.lock().unwrap())
        }

        fn window(&self) -> Option<config::MpvWindow> {
            self.0.lock().unwrap().mpv_window.clone()
        }
    }

    fn report_windowed(observation: &playback::WindowStateObservation) {
        observation.apply_ipc_event(&serde_json::json!({
            "event": "property-change",
            "name": "fullscreen",
            "data": false
        }));
    }

    #[test]
    fn an_older_plays_end_cannot_save_over_a_newer_plays_window() {
        // Review finding pw-5, the reviewer's first probe: play A's end is
        // about to write; while it waits for the settings lock, play B starts
        // and B's end saves B's window; then A's write runs. It still writes
        // A's recents stamp, and not A's window.
        let settings = HeldSettings::default();
        let slot = std::sync::Mutex::new(published([observed_window_session(
            "A",
            crate::player::PlayerKind::External,
        )]));
        let finished = std::cell::Cell::new(false);
        write_play_end(
            |change| {
                slot.lock().unwrap().publish(windowed_session("B"));
                write_play_end(|change| settings.update(change), &slot, "B", |_| {}).unwrap();
                settings.update(change)
            },
            &slot,
            "A",
            |_| finished.set(true),
        )
        .unwrap();
        assert!(finished.get(), "the older play's recents stamp is still written");
        assert_eq!(
            settings.window(),
            Some(config::MpvWindow {
                fullscreen: Some(false),
                maximized: Some(false),
                screen: Some("HDMI-1".to_string()),
                ..Default::default()
            }),
            "the newer play's window must stay"
        );
    }

    #[test]
    fn an_exit_that_waited_cannot_save_an_earlier_look_over_the_plays_end() {
        // Review finding pw-5, the reviewer's second probe: quitting looks at
        // the play's window (full screen) and waits for the settings lock;
        // meanwhile the play reports that it left full screen and its end
        // saves that. Quitting then writes what is true when it writes.
        let settings = HeldSettings::default();
        let play = observed_window_session("play", crate::player::PlayerKind::External);
        let slot = std::sync::Mutex::new(published([play.clone()]));
        remember_window_on_exit_with(
            &slot,
            || settings.read(),
            |change| {
                report_windowed(&play.observation);
                write_play_end(|change| settings.update(change), &slot, "play", |_| {}).unwrap();
                settings.update(change)
            },
        );
        assert_eq!(settings.window().and_then(|window| window.fullscreen), Some(false));
    }

    #[test]
    fn a_plays_end_that_waited_cannot_save_an_earlier_look_over_an_exit() {
        // The other order: the play's end waits for the settings lock while
        // a later report arrives and quitting saves it.
        let settings = HeldSettings::default();
        let play = observed_window_session("play", crate::player::PlayerKind::External);
        let slot = std::sync::Mutex::new(published([play.clone()]));
        write_play_end(
            |change| {
                report_windowed(&play.observation);
                remember_window_on_exit_with(&slot, || settings.read(), |change| settings.update(change));
                settings.update(change)
            },
            &slot,
            "play",
            |_| {},
        )
        .unwrap();
        assert_eq!(settings.window().and_then(|window| window.fullscreen), Some(false));
    }

    #[test]
    fn video_player_setting_stores_only_embedded_and_rejects_unknown_values() {
        let dir = std::env::temp_dir().join(format!("vela-player-setting-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let lock = dir.join("config.lock");
        for (player, expected) in [("embedded", Some("embedded")), ("external", None)] {
            config::update_at(&path, &lock, |cfg| apply_player(cfg, player)).unwrap();
            let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved.get("player"), expected.map(serde_json::Value::from).as_ref());
        }
        let saved = std::fs::read(&path).unwrap();
        for player in ["", "Embedded", "external ", "internal"] {
            assert_eq!(
                config::update_at(&path, &lock, |cfg| apply_player(cfg, player)),
                Err("unknown video player".to_string())
            );
            assert_eq!(std::fs::read(&path).unwrap(), saved);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn leaving_remember_removes_the_stored_window() {
        let stored = config::MpvWindow {
            fullscreen: Some(true),
            ..Default::default()
        };
        for mode in [
            config::MpvWindowMode::Fullscreen,
            config::MpvWindowMode::Default,
        ] {
            let mut cfg = config::AppConfig {
                mpv_window: Some(stored.clone()),
                ..Default::default()
            };
            apply_mpv_window_mode(&mut cfg, mode);
            assert_eq!(cfg.mpv_window_mode.as_deref(), Some(mode.as_str()));
            assert_eq!(cfg.mpv_window, None, "{mode:?} must not keep the window");
        }
        // Remember is the default and is stored as no value; what it has
        // stored stays.
        let mut cfg = config::AppConfig {
            mpv_window_mode: Some("fullscreen".to_string()),
            mpv_window: Some(stored.clone()),
            ..Default::default()
        };
        apply_mpv_window_mode(&mut cfg, config::MpvWindowMode::Remember);
        assert_eq!(cfg.mpv_window_mode, None);
        assert_eq!(cfg.mpv_window, Some(stored));
    }

    // ---- the screen a play is shown on, decided once (review findings pw-1
    // and pw-2): `screen_for_play`, `display::profile_basis`, `rank_and_place`

    /// An output connected now, by these names, at this size.
    fn output(names: &[&str], width_px: u32, height_px: u32) -> display::Output {
        display::Output {
            names: names.iter().map(|name| name.to_string()).collect(),
            width_px,
            height_px,
            position: None,
        }
    }

    /// Screens as seen with Vela's window on `velas`, these outputs connected.
    fn screens_with(velas: &str, connected: &[display::Output]) -> display::Screens {
        display::Screens {
            velas: Some(velas.to_string()),
            velas_output: connected
                .iter()
                .find(|output| output.names.iter().any(|name| name == velas))
                .cloned(),
            connected: Some(connected.to_vec()),
            seen: connected.to_vec(),
        }
    }

    /// DP-1, a 4K HDR screen, and HDMI-1, a 1080p one.
    fn two_screens() -> [display::Output; 2] {
        [output(&["DP-1"], 3840, 2160), output(&["HDMI-1"], 1920, 1080)]
    }

    /// A play whose window was observed on these screens, at this size.
    fn session_observed_on(
        session_id: &str,
        player: crate::player::PlayerKind,
        names: &[&str],
        size: Option<(u32, u32)>,
    ) -> PlaybackWindowSession {
        let observation = playback::WindowStateObservation::default();
        let mut events = vec![("display-names", serde_json::json!(names))];
        if let Some((width, height)) = size {
            events.push(("display-width", serde_json::json!(width)));
            events.push(("display-height", serde_json::json!(height)));
        }
        for (name, data) in events {
            observation.apply_ipc_event(&serde_json::json!({
                "event": "property-change",
                "name": name,
                "data": data
            }));
        }
        PlaybackWindowSession {
            session_id: session_id.to_string(),
            player,
            observation,
        }
    }

    /// Two copies of one title: 4K HDR and 1080p SDR.
    fn two_copies() -> Vec<crate::selection::PlaybackCandidate> {
        let copy = |version: &str, width, height, hdr| crate::selection::PlaybackCandidate {
            source_id: "server".to_string(),
            version_id: version.to_string(),
            width,
            height,
            hdr,
            bitrate: 10,
            direct_play_rank: 0,
            locality: crate::locality::EndpointLocality::Lan,
        };
        vec![copy("4k-hdr", 3840, 2160, true), copy("1080p-sdr", 1920, 1080, false)]
    }

    /// The Compatible target for the decided screen, made by the real
    /// `compatibility_target_from`, no overrides, with its HDR state given
    /// (the system is not asked here).
    fn target_for(
        screen: &PlayScreen,
        screens: &display::Screens,
        hdr: display::HdrState,
    ) -> crate::selection::CompatibilityTarget {
        tauri::async_runtime::block_on(compatibility_target_from(
            screen,
            screens,
            display::DisplayOverrides::default(),
            async |_: &display::ProfileBasis| hdr,
        ))
    }

    #[test]
    fn a_compatible_target_is_made_for_the_decided_screen() {
        // Third review of finding pw-1, comment 6: the target's construction
        // itself, with made-up screens. DP-1 (4K) is decided; Vela's window
        // is on HDMI-1 (1080p). The target is DP-1's, the HDR state is asked
        // for DP-1 and the answer counts, and the overrides go on top.
        use crate::player::PlayerKind::External;
        let screens = screens_with("HDMI-1", &two_screens());
        let screen = screen_for_play(&PlaybackWindowRecord::default(), None, External, Some("DP-1"), &screens);
        assert_eq!(screen.name.as_deref(), Some("DP-1"));
        let make = |overrides, answer: display::HdrState| {
            let asked = std::cell::RefCell::new(Vec::new());
            let target = tauri::async_runtime::block_on(compatibility_target_from(
                &screen,
                &screens,
                overrides,
                async |basis: &display::ProfileBasis| {
                    asked.borrow_mut().push((basis.name.clone(), basis.width_px, basis.height_px));
                    answer
                },
            ));
            (
                (target.width, target.height, target.hdr),
                asked.into_inner(),
            )
        };
        let dp1 = vec![(Some("DP-1".to_string()), 3840, 2160)];
        assert_eq!(
            make(display::DisplayOverrides::default(), display::HdrState::Enabled),
            ((3840, 2160, display::HdrState::Enabled), dp1.clone()),
            "the decided output's size, and its HDR state asked for it"
        );
        assert_eq!(
            make(display::DisplayOverrides::default(), display::HdrState::Disabled),
            ((3840, 2160, display::HdrState::Disabled), dp1.clone()),
            "the HDR answer counts"
        );
        let overrides = display::DisplayOverrides {
            resolution: Some(display::ResolutionOverride::P1080),
            hdr: Some(display::HdrOverride::Disabled),
        };
        assert_eq!(
            make(overrides, display::HdrState::Enabled),
            ((1920, 1080, display::HdrState::Disabled), dp1),
            "the overrides go on top"
        );
    }

    #[test]
    fn a_compatible_target_is_the_decided_screens_when_what_is_connected_is_not_known() {
        // The attack on the fourth repair, finding 1, its two probes, from
        // what was seen through the decision of the screen to the target:
        // the list is incomplete, so nothing is known to be connected, and
        // the saved first screen is still ranked for its own size, not for
        // Vela's screen.
        use crate::player::PlayerKind::External;
        use display::{NamedMonitor, PlatformOutputs};
        let target_of = |screens: &display::Screens, saved: &str| {
            let screen = screen_for_play(&PlaybackWindowRecord::default(), None, External, Some(saved), screens);
            let target = tauri::async_runtime::block_on(compatibility_target_from(
                &screen,
                screens,
                display::DisplayOverrides::default(),
                async |_: &display::ProfileBasis| display::HdrState::Disabled,
            ));
            (screen.name, target.width, target.height)
        };
        // Wayland: Vela on a 1080p screen the compositor lists by model only.
        let model = NamedMonitor::for_test("U2720Q", Some("U2720Q"), 1920, 1080, 0);
        let wayland = display::screens_from(
            Some(model.clone()),
            Some(vec![model]),
            PlatformOutputs::Incomplete(vec![
                output(&["U2720Q"], 1920, 1080),
                output(&["DP-1", "XG27UQDMS"], 3840, 2160),
            ]),
        );
        assert_eq!(wayland.connected, None);
        assert_eq!(target_of(&wayland, "DP-1"), (Some("DP-1".to_string()), 3840, 2160), "Wayland");
        // macOS: one monitor without the name mpv takes for it.
        let first = NamedMonitor::for_test("Monitor #1", None, 5120, 2880, 0);
        let second = NamedMonitor::for_test("Monitor #2", Some("LG HDR 4K (7)"), 3840, 2160, 5120);
        let mac = display::screens_from(Some(first.clone()), Some(vec![first, second]), PlatformOutputs::NoneToAdd);
        assert_eq!(mac.connected, None);
        assert_eq!(
            target_of(&mac, "LG HDR 4K (7)"),
            (Some("LG HDR 4K (7)".to_string()), 3840, 2160),
            "macOS"
        );
    }

    #[test]
    fn a_compatible_target_counts_the_size_observed_on_the_decided_screen() {
        // The attack on the fourth repair, finding 2: the size mpv observed
        // on the decided output counts over its listed size. The last play
        // was observed on DP-1 at 2560x1440, which is listed at 4K; Vela's
        // window is on HDMI-1.
        use crate::player::PlayerKind::External;
        let screens = screens_with("HDMI-1", &two_screens());
        let record = published([session_observed_on("last", External, &["DP-1"], Some((2560, 1440)))]);
        let screen = screen_for_play(&record, None, External, None, &screens);
        assert_eq!(screen.name.as_deref(), Some("DP-1"));
        assert!(screen.observed.is_some(), "the name was taken from the observation");
        let target = target_for(&screen, &screens, display::HdrState::Disabled);
        assert_eq!(
            (target.width, target.height),
            (2560, 1440),
            "the size observed on the decided output counts"
        );
    }

    /// The copy a Compatible choice gives and where the play is shown.
    fn compatible_choice(
        screen: &PlayScreen,
        screens: &display::Screens,
        hdr: display::HdrState,
    ) -> (String, Option<String>) {
        let target = target_for(screen, screens, hdr);
        let (winner, destination) = rank_and_place(
            &mut two_copies(),
            Ranking::ForScreen {
                screen: screen.clone(),
                target,
            },
        )
        .unwrap();
        let PlayDestination::RankedFor(screen) = destination else {
            panic!("a Compatible choice carries the screen it was ranked for: {destination:?}");
        };
        (winner.version_id, screen.name)
    }

    #[test]
    fn a_compatible_choice_follows_the_screen_the_play_opens_on() {
        // Per player and per record. Where this test said "nothing" (the
        // screen holding Vela's window, looked up at the launch), the screen
        // is now named at once: VELAS.
        use crate::player::PlayerKind::{Embedded, External};
        let screens = unlisted_screens();
        let decide = |record: &PlaybackWindowRecord, replace: Option<&str>, upcoming| {
            screen_for_play(record, replace, upcoming, None, &screens).name
        };
        let named = |name: &str| Some(name.to_string());
        let external = published([observed_window_session("last", External)]);
        assert_eq!(
            decide(&external, None, External),
            named("DP-1"),
            "a manual play opens on the last window's screen, so it is chosen for that one"
        );
        assert_eq!(decide(&external, Some("other"), External), named("DP-1"));
        let embedded = published([observed_window_session("embedded", Embedded)]);
        assert_eq!(
            decide(&embedded, Some("embedded"), Embedded),
            named("DP-1"),
            "an embedded play's exact successor keeps its observed display"
        );
        assert_eq!(decide(&embedded, None, Embedded), named(VELAS));
        assert_eq!(decide(&embedded, Some("stale"), Embedded), named(VELAS));
        assert_eq!(
            decide(&embedded, None, External),
            named(VELAS),
            "no mpv window yet in this run: the next one opens on Vela's screen"
        );
        assert_eq!(decide(&PlaybackWindowRecord::default(), None, External), named(VELAS));
        // An embedded play after an external one: the next play in mpv's
        // window opens on the external play's screen, so that is the one it
        // counts; the next embedded play is shown in Vela's window.
        let both = published([
            windowed_session("external"),
            observed_window_session("embedded", Embedded),
        ]);
        assert_eq!(decide(&both, None, External), named("HDMI-1"));
        assert_eq!(decide(&both, Some("embedded"), External), named("HDMI-1"));
        assert_eq!(decide(&both, Some("embedded"), Embedded), named("DP-1"));
        assert_eq!(decide(&both, None, Embedded), named(VELAS));
        // A play that wanted the embedded player and fell back to mpv's own
        // window at start is published as an external play. The next embedded
        // play that replaces it (the next item of a playlist) is not the
        // successor of an embedded play: it is shown in Vela's window, so it
        // is decided for Vela's screen, not for the mpv window's.
        let fell_back = published([observed_window_session("last", External)]);
        assert_eq!(
            decide(&fell_back, Some("last"), Embedded),
            named(VELAS),
            "only an embedded play's successor keeps its observed screen"
        );
    }

    #[test]
    fn previous_play_screen_is_remembered_even_when_it_is_velas_screen() {
        use crate::player::PlayerKind::{Embedded, External};
        let screens = screens_with("DP-1", &two_screens());
        for player in [External, Embedded] {
            let record = published([session_observed_on("last", player, &["DP-1"], None)]);
            let screen = screen_for_play(&record, Some("last"), player, None, &screens);
            assert_eq!(screen.name.as_deref(), Some("DP-1"));
            assert_eq!(screen.source, playback::ScreenSource::Remembered);
            assert!(screen.observed.is_some());
        }
    }

    #[test]
    fn saved_window_screen_is_remembered_without_an_observation() {
        let cfg = config::AppConfig {
            mpv_window: Some(config::MpvWindow {
                screen: Some("DP-1".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (_, saved) = config::first_window_of_run(&cfg).unwrap();
        let screen = screen_for_play(
            &PlaybackWindowRecord::default(),
            None,
            crate::player::PlayerKind::External,
            saved.as_deref(),
            &screens_with("HDMI-1", &two_screens()),
        );
        assert_eq!(screen.name.as_deref(), Some("DP-1"));
        assert_eq!(screen.source, playback::ScreenSource::Remembered);
        assert!(screen.observed.is_none());
    }

    #[test]
    fn velas_screen_is_a_fallback_when_nothing_remembered_is_usable() {
        use crate::player::PlayerKind::External;
        let screens = screens_with("HDMI-1", &two_screens());
        for record in [
            PlaybackWindowRecord::default(),
            published([session_observed_on("unobserved", External, &[], None)]),
        ] {
            let screen = screen_for_play(&record, None, External, None, &screens);
            assert_eq!(screen.name.as_deref(), Some("HDMI-1"));
            assert_eq!(screen.source, playback::ScreenSource::Fallback);
            assert!(screen.observed.is_none());
        }
        for mode in ["fullscreen", "default"] {
            let cfg = config::AppConfig {
                mpv_window_mode: Some(mode.into()),
                mpv_window: Some(config::MpvWindow {
                    screen: Some("DP-1".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let (_, saved) = config::first_window_of_run(&cfg).unwrap();
            let screen = screen_for_play(
                &PlaybackWindowRecord::default(), None, External, saved.as_deref(), &screens,
            );
            assert_eq!(screen.name.as_deref(), Some("HDMI-1"));
            assert_eq!(screen.source, playback::ScreenSource::Fallback);
        }
    }

    #[test]
    fn a_disconnected_remembered_screen_becomes_a_fallback() {
        use crate::player::PlayerKind::External;
        let screens = screens_with("HDMI-1", &[output(&["HDMI-1"], 1920, 1080)]);
        for (record, saved) in [
            (published([session_observed_on("last", External, &["DP-1"], None)]), None),
            (PlaybackWindowRecord::default(), Some("DP-1")),
        ] {
            let screen = screen_for_play(&record, None, External, saved, &screens);
            assert_eq!(screen.name.as_deref(), Some("HDMI-1"));
            assert_eq!(screen.source, playback::ScreenSource::Fallback);
            assert!(screen.observed.is_none());
        }
    }

    #[test]
    fn screen_provenance_survives_ranking_and_the_launch_decision() {
        use playback::ScreenSource::{Fallback, Remembered};
        for source in [Fallback, Remembered] {
            let screen = PlayScreen {
                name: Some("HDMI-1".into()),
                source,
                observed: None,
            };
            let target = target_for(
                &screen,
                &screens_with("HDMI-1", &two_screens()),
                display::HdrState::Disabled,
            );
            let (_, ranked) = rank_and_place(
                &mut two_copies(),
                Ranking::ForScreen { screen: screen.clone(), target },
            ).unwrap();
            let selected = tauri::async_runtime::block_on(screen_at_launch(ranked, async || {
                panic!("a ranked screen must keep its original decision")
            }));
            assert_eq!(selected, screen);
            let selected = tauri::async_runtime::block_on(screen_at_launch(
                PlayDestination::DecidedAtLaunch, async || screen.clone(),
            ));
            assert_eq!(selected, screen);
        }
    }

    #[test]
    fn a_play_opens_on_the_screen_its_copy_was_ranked_for() {
        // Review finding pw-1, the reviewer's first probe: the copy is ranked
        // for DP-1, where the last mpv window was; while the stream is
        // resolved that mpv reports HDMI-1. The play opens on DP-1, the screen
        // its copy was chosen for. The steps are the play path's, in its order.
        use crate::player::PlayerKind::External;
        let last = session_observed_on("last", External, &["DP-1"], Some((3840, 2160)));
        last.observation.apply_ipc_event(&serde_json::json!({
            "event": "property-change", "name": "fullscreen", "data": false
        }));
        let slot = std::sync::Mutex::new(published([last.clone()]));
        let screens = screens_with("HDMI-1", &two_screens());
        // Choosing the copy (`select_playback_version`).
        let screen = screen_for_play(&slot.lock().unwrap(), None, External, None, &screens);
        let (copy, destination) = compatible_choice(&screen, &screens, display::HdrState::Enabled);
        assert_eq!((copy.as_str(), destination.as_deref()), ("4k-hdr", Some("DP-1")));
        // A late report while the stream is resolved.
        for (name, data) in [
            ("display-names", serde_json::json!(["HDMI-1"])),
            ("fullscreen", serde_json::json!(true)),
        ] {
            last.observation.apply_ipc_event(&serde_json::json!({
                "event": "property-change", "name": name, "data": data
            }));
        }
        // After resolution the window's state is still looked at now...
        let window = opening_window(&slot.lock().unwrap(), Default::default());
        assert_eq!(window.fullscreen, Some(true));
        // ...and the screen is the one carried, which the copy was ranked
        // for; deciding again would give the other one.
        assert_eq!(
            screen_for_play(&slot.lock().unwrap(), None, External, None, &screens).name.as_deref(),
            Some("HDMI-1")
        );
        assert_eq!(destination.as_deref(), Some("DP-1"));
    }

    #[test]
    fn the_screen_holding_velas_window_is_carried_by_name() {
        // Review finding pw-1, comment 1: a play with no screen to inherit
        // is ranked for the screen holding Vela's window, and must open on
        // that screen, by name, even if Vela's window moves to another
        // screen while the stream is resolved.
        use crate::player::PlayerKind::External;
        let record = PlaybackWindowRecord::default();
        let before = screens_with("HDMI-1", &two_screens());
        let screen = screen_for_play(&record, None, External, None, &before);
        assert_eq!(screen.name.as_deref(), Some("HDMI-1"), "a concrete output, by name");
        let (copy, destination) = compatible_choice(&screen, &before, display::HdrState::Disabled);
        assert_eq!(copy, "1080p-sdr", "ranked for HDMI-1, a 1080p SDR screen");
        assert_eq!(destination.as_deref(), Some("HDMI-1"));
        // Vela's window is moved to DP-1. A second look would now name DP-1,
        // which the 1080p copy was not chosen for; the selection keeps
        // HDMI-1, and the launch takes nothing else (the play path's text is
        // held by tests/player-window-ui.test.mjs).
        let after = screens_with("DP-1", &two_screens());
        assert_eq!(
            screen_for_play(&record, None, External, None, &after).name.as_deref(),
            Some("DP-1")
        );
        assert_eq!(destination.as_deref(), Some("HDMI-1"));
    }

    #[test]
    fn the_first_play_of_a_run_is_ranked_for_the_saved_screen_it_opens_on() {
        // Review finding pw-1, comment 4, and the plan's two "left as they
        // are" items about the first window's screen: nothing played yet in
        // this run, the setting saved DP-1, Vela's window is on HDMI-1.
        use crate::player::PlayerKind::External;
        let record = PlaybackWindowRecord::default();
        let cfg = config::AppConfig {
            mpv_window: Some(config::MpvWindow {
                screen: Some("DP-1".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (_, saved) = config::first_window_of_run(&cfg).unwrap();
        let screens = screens_with("HDMI-1", &two_screens());
        let screen = screen_for_play(&record, None, External, saved.as_deref(), &screens);
        assert_eq!(screen.name.as_deref(), Some("DP-1"));
        assert_eq!(
            compatible_choice(&screen, &screens, display::HdrState::Enabled),
            ("4k-hdr".to_string(), Some("DP-1".to_string())),
            "ranked for the saved screen, the one it opens on"
        );
        // The saved screen is no longer connected: the play goes to Vela's
        // screen, by name, and is ranked for it.
        let unplugged = screens_with("HDMI-1", &[output(&["HDMI-1"], 1920, 1080)]);
        let screen = screen_for_play(&record, None, External, saved.as_deref(), &unplugged);
        assert_eq!(
            compatible_choice(&screen, &unplugged, display::HdrState::Disabled),
            ("1080p-sdr".to_string(), Some("HDMI-1".to_string()))
        );
        // A setting that does not use the saved screen sends the first play
        // to Vela's screen.
        let full_screen = config::AppConfig {
            mpv_window_mode: Some("fullscreen".to_string()),
            ..cfg
        };
        let (_, saved) = config::first_window_of_run(&full_screen).unwrap();
        assert_eq!(saved, None);
        assert_eq!(
            screen_for_play(&record, None, External, saved.as_deref(), &screens).name.as_deref(),
            Some("HDMI-1")
        );
    }

    #[test]
    fn a_screen_that_is_not_connected_is_passed_over() {
        // Review finding pw-1, comment 2, what is checked: the output a play
        // is decided to be shown on is connected when it is decided.
        use crate::player::PlayerKind::{Embedded, External};
        let only_hdmi = screens_with("HDMI-1", &[output(&["HDMI-1"], 1920, 1080)]);
        let on_dp1 = published([session_observed_on("last", External, &["DP-1"], Some((3840, 2160)))]);
        let screen = screen_for_play(&on_dp1, None, External, None, &only_hdmi);
        assert_eq!(
            screen,
            PlayScreen { name: Some("HDMI-1".to_string()), ..Default::default() },
            "the last window's screen is gone: Vela's screen, and the observation does not count"
        );
        assert_eq!(
            display::profile_basis(screen.name.as_deref(), screen.observed.as_ref(), &only_hdmi).width_px,
            1920
        );
        // An embedded play's successor whose screen is gone.
        let embedded = published([session_observed_on("embedded", Embedded, &["DP-1"], None)]);
        assert_eq!(
            screen_for_play(&embedded, Some("embedded"), Embedded, None, &only_hdmi).name.as_deref(),
            Some("HDMI-1")
        );
        // Connected under another of its names (Wayland: the model Tauri
        // gives and the connector mpv gives).
        let both_names = screens_with("XG27UQDMS", &[output(&["DP-1", "XG27UQDMS"], 3840, 2160)]);
        assert_eq!(
            screen_for_play(&on_dp1, None, External, None, &both_names).name.as_deref(),
            Some("DP-1")
        );
        // The outputs could not be listed, or the list names none: nothing
        // can be told, and the name stands as before.
        for unknown in [
            unlisted_screens(),
            display::Screens {
                velas: Some(VELAS.to_string()),
                velas_output: None,
                connected: Some(vec![output(&[], 1920, 1080)]),
                seen: vec![output(&[], 1920, 1080)],
            },
        ] {
            assert_eq!(
                screen_for_play(&on_dp1, None, External, None, &unknown).name.as_deref(),
                Some("DP-1")
            );
        }
        // Nothing is named at all: no name, as before.
        let nameless = display::Screens {
            velas: None,
            velas_output: None,
            connected: Some(vec![output(&["HDMI-1"], 1920, 1080)]),
            seen: vec![output(&["HDMI-1"], 1920, 1080)],
        };
        assert_eq!(
            screen_for_play(&on_dp1, None, External, None, &nameless),
            PlayScreen::default()
        );
    }

    #[test]
    fn a_remembered_screen_stays_when_what_is_connected_is_not_known() {
        // Third review of finding pw-1, comment 1, the reviewer's probe: on
        // Wayland the compositor's list could not be read, while Tauri still
        // lists its monitors by model. The remembered DP-1 is connected, and
        // must stay the destination; it is not passed over for Vela's screen.
        use crate::player::PlayerKind::External;
        use display::{NamedMonitor, PlatformOutputs};
        let on_dp1 = published([session_observed_on("last", External, &["DP-1"], Some((3840, 2160)))]);
        let model = NamedMonitor::for_test("XG27UQDMS", Some("XG27UQDMS"), 3840, 2160, 0);
        let seen = |platform| display::screens_from(Some(model.clone()), Some(vec![model.clone()]), platform);
        let unread = seen(PlatformOutputs::Incomplete(Vec::new()));
        assert_eq!(
            screen_for_play(&on_dp1, None, External, None, &unread).name.as_deref(),
            Some("DP-1"),
            "nothing is known to be connected: the remembered screen stands"
        );
        // An output listed by its model only: the same.
        let models_only = seen(PlatformOutputs::Incomplete(vec![output(&["XG27UQDMS"], 3840, 2160)]));
        assert_eq!(
            screen_for_play(&on_dp1, None, External, None, &models_only).name.as_deref(),
            Some("DP-1")
        );
        // The same list read in full, naming DP-3 only: DP-1 is gone, and
        // the play goes to Vela's screen, by its connector.
        let complete = seen(PlatformOutputs::Complete(vec![output(&["DP-3", "XG27UQDMS"], 3840, 2160)]));
        assert_eq!(
            screen_for_play(&on_dp1, None, External, None, &complete).name.as_deref(),
            Some("DP-3")
        );
    }

    #[test]
    fn an_observation_across_several_screens_is_shown_on_its_first() {
        // Review finding pw-1, comment 3: a window across several screens
        // reports them all; the screen decided, ranked for and opened on is
        // the first, with two screens and three, in either order.
        use crate::player::PlayerKind::External;
        let three = [
            output(&["DP-1"], 3840, 2160),
            output(&["HDMI-1"], 1920, 1080),
            output(&["eDP-1"], 2560, 1440),
        ];
        for (names, size, first, connected) in [
            (vec!["DP-1", "HDMI-1"], (3000, 2000), "DP-1", &three[..2]),
            (vec!["HDMI-1", "DP-1"], (1600, 900), "HDMI-1", &three[..2]),
            (vec!["eDP-1", "DP-1", "HDMI-1"], (2400, 1350), "eDP-1", &three[..]),
            (vec!["HDMI-1", "eDP-1", "DP-1"], (1280, 720), "HDMI-1", &three[..]),
        ] {
            let record = published([session_observed_on("last", External, &names, Some(size))]);
            let screens = screens_with("DP-1", connected);
            let screen = screen_for_play(&record, None, External, None, &screens);
            assert_eq!(screen.name.as_deref(), Some(first), "{names:?}");
            let basis = display::profile_basis(screen.name.as_deref(), screen.observed.as_ref(), &screens);
            assert_eq!(
                (basis.name.as_deref(), basis.width_px, basis.height_px),
                (Some(first), size.0, size.1),
                "ranked for the screen it is shown on, at the size observed there: {names:?}"
            );
            let (_, destination) = compatible_choice(&screen, &screens, display::HdrState::Disabled);
            assert_eq!(destination.as_deref(), Some(first));
        }
    }

    #[test]
    fn the_ranking_ranks_by_its_policy_and_places_on_the_decided_screen() {
        // Review finding pw-2, comment 6: the ranking step of
        // `select_playback_version`, on behaviour. A 1080p SDR screen.
        // Third review of pw-1, comment 5: only a ranking for a screen
        // carries that screen; any other leaves it to the launch (where this
        // test held the decided screen for Best, Fastest and a Compatible
        // ranking without its target, it now holds DecidedAtLaunch).
        use crate::selection::PlaybackSourcePolicy::{Best, Compatible, Fastest};
        let screens = screens_with("HDMI-1", &two_screens());
        let screen = screen_for_play(
            &PlaybackWindowRecord::default(),
            None,
            crate::player::PlayerKind::External,
            None,
            &screens,
        );
        let target = target_for(&screen, &screens, display::HdrState::Disabled);
        let rank = |ranking| {
            let (winner, destination) = rank_and_place(&mut two_copies(), ranking).unwrap();
            (winner.version_id, destination)
        };
        let for_screen = || Ranking::ForScreen {
            screen: screen.clone(),
            target,
        };
        assert_eq!(
            rank(for_screen()),
            ("1080p-sdr".to_string(), PlayDestination::RankedFor(screen.clone()))
        );
        let at_launch = PlayDestination::DecidedAtLaunch;
        assert_eq!(rank(Ranking::ByPolicy(Best)), ("4k-hdr".to_string(), at_launch.clone()));
        assert_eq!(rank(Ranking::ByPolicy(Fastest)), ("4k-hdr".to_string(), at_launch.clone()));
        assert_eq!(
            rank(Ranking::ByPolicy(Compatible)),
            ("4k-hdr".to_string(), at_launch),
            "without its target a Compatible ranking is a Best one"
        );
        assert_eq!(rank_and_place(&mut [], for_screen()), None, "no copy, no choice");
    }

    #[test]
    fn only_a_compatible_choice_fixes_the_screen_before_resolution() {
        // Third review of finding pw-1, comment 5, and the plan's Slice 1:
        // a play whose copy was not ranked for a screen (Best here) decides
        // its screen at the launch, after the stream is resolved, so a
        // report from the play before that arrives meanwhile counts. The
        // steps are the play path's, in its order.
        use crate::player::PlayerKind::{Embedded, External};
        let last = session_observed_on("last", External, &["DP-1"], Some((3840, 2160)));
        let slot = std::sync::Mutex::new(published([last.clone()]));
        let screens = screens_with("HDMI-1", &two_screens());
        // The choice of copy, by Best: no screen.
        let (_, destination) = rank_and_place(
            &mut two_copies(),
            Ranking::ByPolicy(crate::selection::PlaybackSourcePolicy::Best),
        )
        .unwrap();
        assert_eq!(destination, PlayDestination::DecidedAtLaunch);
        // A late report while the stream is resolved: the window moved.
        last.observation.apply_ipc_event(&serde_json::json!({
            "event": "property-change", "name": "display-names", "data": ["HDMI-1"]
        }));
        // The launch decides, once, as for mpv's own window.
        let decided = std::cell::Cell::new(0);
        let launch = |destination| {
            tauri::async_runtime::block_on(screen_at_launch(destination, async || {
                decided.set(decided.get() + 1);
                screen_for_play(&slot.lock().unwrap(), None, External, None, &screens)
            }))
        };
        assert_eq!(launch(destination).name, Some("HDMI-1".to_string()), "the late report counts");
        assert_eq!(decided.get(), 1, "decided once, at the launch");
        // A Compatible copy ranked for DP-1 is shown on DP-1, and the launch
        // looks at nothing.
        assert_eq!(
            launch(PlayDestination::RankedFor(PlayScreen {
                name: Some("DP-1".to_string()),
                source: playback::ScreenSource::Remembered,
                observed: None,
            })).name,
            Some("DP-1".to_string())
        );
        assert_eq!(decided.get(), 1, "a Compatible copy's screen is not decided again");
        assert_eq!(launch(PlayDestination::RankedFor(PlayScreen::default())).name, None);
        assert_eq!(decided.get(), 1);
        // A play that wants the embedded player is decided at the launch as
        // for mpv's own window, where it opens if the embedded player cannot
        // start it: where the last mpv window is, as before this work. The
        // embedded rule would have given Vela's screen.
        assert_eq!(
            screen_for_play(&slot.lock().unwrap(), None, External, None, &screens).name,
            Some("HDMI-1".to_string())
        );
        let gone = published([session_observed_on("gone", External, &["DP-1"], None)]);
        assert_eq!(
            screen_for_play(&gone, None, External, None, &screens).name,
            Some("DP-1".to_string())
        );
        assert_eq!(
            screen_for_play(&gone, None, Embedded, None, &screens).name,
            Some("HDMI-1".to_string())
        );
    }

    #[test]
    fn an_embedded_play_is_ranked_for_the_screen_holding_velas_window() {
        // Review finding pw-2, the reviewer's case: the last play ran in
        // mpv's own window on DP-1, and the user's next play will run in the
        // embedded player, inside Vela's window, on HDMI-1. It is ranked for
        // HDMI-1, not for DP-1.
        use crate::player::PlayerKind::{Embedded, External};
        let external = published([session_observed_on("external", External, &["DP-1"], Some((3840, 2160)))]);
        let screens = screens_with("HDMI-1", &two_screens());
        let screen = screen_for_play(&external, None, Embedded, None, &screens);
        assert_eq!(
            compatible_choice(&screen, &screens, display::HdrState::Disabled),
            ("1080p-sdr".to_string(), Some("HDMI-1".to_string()))
        );
    }

    #[test]
    fn a_play_that_cannot_run_embedded_is_ranked_for_the_mpv_window_it_opens() {
        // Review finding pw-2, a play the setting sends to the embedded
        // player while it cannot run (here: chosen after this run started).
        // The play runs in mpv's own window, which opens on the last mpv
        // window's screen, DP-1; its copy is ranked for DP-1 too. The steps
        // are the play path's, in its order: the player is chosen, then the
        // screen is decided, the copy ranked for it, and the window opens.
        use crate::player::PlayerKind::{Embedded, External};
        let record = published([session_observed_on("last", External, &["DP-1"], Some((3840, 2160)))]);
        let screens = screens_with("HDMI-1", &two_screens());
        let choice = crate::player::choose(
            Embedded,
            &Err(crate::player::EmbeddedUnavailable::NeedsRestart),
        );
        assert_eq!(choice.kind, External);
        let screen = screen_for_play(&record, None, choice.kind, None, &screens);
        assert_eq!(
            compatible_choice(&screen, &screens, display::HdrState::Enabled),
            ("4k-hdr".to_string(), Some("DP-1".to_string())),
            "the play opens on the screen its copy was ranked for"
        );
        // The same play when the embedded player can run is shown in Vela's
        // window and ranked for the screen holding it.
        let choice = crate::player::choose(Embedded, &Ok(()));
        let screen = screen_for_play(&record, None, choice.kind, None, &screens);
        assert_eq!(screen.name.as_deref(), Some("HDMI-1"));
    }

    // Review finding pw-2, comment 5: an embedded play that could run and
    // then cannot start. From the choice of player, through the decision of
    // its screen and the ranking of its copy, to the mpv window `play` starts
    // in its place, with stand-ins for the embedded player and for mpv.
    #[cfg(unix)]
    #[test]
    fn a_play_the_embedded_player_cannot_start_opens_where_its_copy_was_ranked() {
        use crate::playback::{embedded_spec, mpv_is, stand_in_for_mpv, FailingLauncher};
        use crate::player::PlayerKind::{Embedded, External};
        use std::sync::atomic::AtomicBool;
        use std::sync::{Arc, Mutex};
        // The last play ran in mpv's own window on DP-1; Vela's window is on
        // HDMI-1; the embedded player can run.
        let record = published([session_observed_on("last", External, &["DP-1"], Some((3840, 2160)))]);
        let screens = screens_with("HDMI-1", &two_screens());
        let choice = crate::player::choose(Embedded, &Ok(()));
        assert_eq!(choice.kind, Embedded);
        let screen = screen_for_play(&record, None, choice.kind, None, &screens);
        let target = target_for(&screen, &screens, display::HdrState::Disabled);
        assert_eq!(
            (target.width, target.height),
            (1920, 1080),
            "ranked for HDMI-1's size, not for the 4K DP-1 the last mpv window was on"
        );
        // The real ranking, the real selection of its winner, and the real
        // resolution of that selection (second review of finding pw-2): the
        // version that won is the one resolved, out of two copies on one
        // source, the 4K HDR one listed first.
        let (winner, destination) = rank_and_place(
            &mut two_copies(),
            Ranking::ForScreen {
                screen: screen.clone(),
                target,
            },
        )
        .unwrap();
        assert_eq!(winner.version_id, "1080p-sdr", "ranked for HDMI-1");
        let mut probed = HashMap::from([("server".to_string(), "title".to_string())]);
        let selection = selection_for_winner(
            versions_of(&two_copies()),
            &mut probed,
            &winner,
            &catalog_item("server:title", "movie", 1, false),
            choice,
            destination,
        )
        .unwrap_or_else(|_| panic!("the winner is selected"));
        assert_eq!(selection.version_id.as_deref(), Some("1080p-sdr"));
        let resolved = tauri::async_runtime::block_on(resolve_selected(
            &VersionedSource::default(),
            &selection,
            false,
            config::PLAYBACK_QUALITY_ORIGINAL,
        ))
        .unwrap();
        // The launch hands the play the resolved stream and its carried
        // screen (`screen_at_launch`, which looks at nothing for it).
        let PlayDestination::RankedFor(destination) = selection.screen else {
            panic!("a Compatible choice carries its screen");
        };
        let mut spec = embedded_spec();
        spec.url = resolved.url;
        spec.screen_name = destination.name;
        spec.screen_source = destination.source;
        spec.inherited_window_state = opening_window(&record, Default::default());
        let launcher = FailingLauncher {
            asked: Arc::new(Mutex::new(Vec::new())),
        };
        let (program, arguments) = stand_in_for_mpv("late-fallback-screen");
        let found = program.to_string_lossy().into_owned();
        let _mpv = mpv_is(move || Ok(found.clone()));
        let slot = Arc::new(Mutex::new(None));
        let result = playback::play(
            &spec,
            playback::ProgressTarget::None,
            playback::Players {
                slot: &slot,
                shutting_down: &Arc::new(AtomicBool::new(false)),
                embedded: Some(&launcher),
            },
            &Arc::new(PlaybackAdvance::default()),
            "late-fallback".to_string(),
            None,
            None,
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !arguments.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let started_with = std::fs::read_to_string(&arguments).unwrap_or_default();
        // Whatever happened, leave nothing running.
        if let Some(mut player) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = player.kill();
        }
        let _ = std::fs::remove_dir_all(program.parent().unwrap());
        let started = result.unwrap_or_else(|reason| panic!("the play is not failed: {reason}"));
        started.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(started.player, External, "the embedded player could not start it");
        let screen_option = started_with
            .lines()
            .rev()
            .find(|argument| argument.starts_with("--screen-name="));
        assert_eq!(
            screen_option,
            Some("--screen-name=HDMI-1"),
            "the mpv window opens on the screen the copy was ranked for: {started_with}"
        );
        assert_eq!(
            started_with.lines().last(),
            Some("https://media.invalid/server/1080p-sdr"),
            "the mpv window plays the version the copy was ranked for: {started_with}"
        );
    }

    /// The versions a source offers for these candidates, in their order.
    fn versions_of(candidates: &[crate::selection::PlaybackCandidate]) -> Vec<PlaybackVersion> {
        candidates
            .iter()
            .map(|candidate| PlaybackVersion {
                source_id: candidate.source_id.clone(),
                source_name: "Server".to_string(),
                item_key: format!("{}:title", candidate.source_id),
                version_id: candidate.version_id.clone(),
                width: candidate.width,
                height: candidate.height,
                hdr: candidate.hdr,
                bitrate: candidate.bitrate,
                direct_play_rank: candidate.direct_play_rank,
                endpoint: url::Url::parse("https://media.invalid/").unwrap(),
                provider_verified_local: false,
            })
            .collect()
    }

    /// A source whose stream for a version names that version, and which
    /// records what each resolution was asked with: the key, the duration,
    /// the version (`None`: the source's own copy), whether markers were
    /// asked for, and the quality.
    #[derive(Default)]
    struct VersionedSource {
        asked: std::sync::Mutex<Vec<AskedResolution>>,
    }

    /// One resolution asked of `VersionedSource`: key, duration, version,
    /// markers, quality.
    type AskedResolution = (String, Option<u64>, Option<String>, bool, String);

    #[async_trait::async_trait]
    impl crate::source::MediaSource for VersionedSource {
        fn id(&self) -> String {
            "server".to_string()
        }
        fn name(&self) -> String {
            "Server".to_string()
        }
        fn kind(&self) -> &'static str {
            "plex"
        }
        async fn sections(&self) -> Result<Vec<SectionDto>, String> {
            Ok(vec![])
        }
        async fn hubs(&self) -> Result<Vec<HubDto>, String> {
            Ok(vec![])
        }
        async fn items(
            &self,
            _key: &str,
            _ty: &str,
            _sort: Option<&str>,
            _start: usize,
            _size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn search(&self, _query: &str) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn children(
            &self,
            _key: &str,
            _start: usize,
            _size: usize,
        ) -> Result<Vec<ItemDto>, String> {
            Ok(vec![])
        }
        async fn resolve_stream(
            &self,
            key: &str,
            duration_ms: Option<u64>,
            include_markers: bool,
            quality: &str,
        ) -> Result<crate::source::StreamResolution, String> {
            self.asked.lock().unwrap().push((
                key.to_string(),
                duration_ms,
                None,
                include_markers,
                quality.to_string(),
            ));
            Ok(Self::stream(format!("https://media.invalid/{key}/default")))
        }
        async fn resolve_stream_version(
            &self,
            key: &str,
            duration_ms: Option<u64>,
            version_id: &str,
            include_markers: bool,
            quality: &str,
        ) -> Result<crate::source::StreamResolution, String> {
            self.asked.lock().unwrap().push((
                key.to_string(),
                duration_ms,
                Some(version_id.to_string()),
                include_markers,
                quality.to_string(),
            ));
            assert_eq!(key, "title", "resolved by the key its source was probed with");
            Ok(Self::stream(format!("https://media.invalid/server/{version_id}")))
        }
    }

    impl VersionedSource {
        fn stream(url: String) -> crate::source::StreamResolution {
            crate::source::StreamResolution {
                url,
                resume_ms: 0,
                progress: playback::ProgressTarget::None,
                http_headers: Vec::new(),
                delivery: crate::source::Delivery::Original,
                transcode_session: None,
                markers: Vec::new(),
            }
        }
    }

    #[test]
    fn a_selection_without_a_version_plays_the_sources_own_copy() {
        // The other arm of resolve_selected: nothing ranked, the source's
        // default copy.
        let selection = PlaybackSelection {
            source_id: "server".to_string(),
            raw_item_key: "title".to_string(),
            version_id: None,
            item: catalog_item("server:title", "movie", 1, false),
            player: crate::player::choose(crate::player::PlayerKind::External, &Ok(())),
            screen: PlayDestination::DecidedAtLaunch,
        };
        let resolved = tauri::async_runtime::block_on(resolve_selected(
            &VersionedSource::default(),
            &selection,
            false,
            config::PLAYBACK_QUALITY_ORIGINAL,
        ))
        .unwrap();
        assert_eq!(resolved.url, "https://media.invalid/title/default");
    }

    #[test]
    fn a_selection_is_resolved_with_the_plays_duration_markers_and_quality() {
        // The attack on the fourth repair, finding 4: each arm of
        // resolve_selected hands the source the selected item's duration and
        // the play's markers and quality, as they are given.
        let mut item = catalog_item("server:title", "movie", 1, false);
        item.duration_ms = Some(5_400_000);
        let selection = |version_id: Option<&str>| PlaybackSelection {
            source_id: "server".to_string(),
            raw_item_key: "title".to_string(),
            version_id: version_id.map(str::to_string),
            item: item.clone(),
            player: crate::player::choose(crate::player::PlayerKind::External, &Ok(())),
            screen: PlayDestination::DecidedAtLaunch,
        };
        for version_id in [Some("1080p-sdr"), None] {
            for (include_markers, quality) in [(true, "1080p-8"), (false, config::PLAYBACK_QUALITY_ORIGINAL)] {
                let source = VersionedSource::default();
                tauri::async_runtime::block_on(resolve_selected(
                    &source,
                    &selection(version_id),
                    include_markers,
                    quality,
                ))
                .unwrap();
                assert_eq!(
                    source.asked.into_inner().unwrap(),
                    vec![(
                        "title".to_string(),
                        Some(5_400_000),
                        version_id.map(str::to_string),
                        include_markers,
                        quality.to_string(),
                    )],
                    "version {version_id:?}, markers {include_markers}, quality {quality}"
                );
            }
        }
    }

    #[test]
    fn the_winner_is_selected_by_its_source_and_its_version() {
        // The attack on the fourth repair, finding 3: two servers number
        // their copies alike (Plex media ids are per server), and the winner
        // is the second server's "1". It is that server's copy that is
        // selected and routed, not the first one listed with that id.
        let copy = |source: &str, width, height| crate::selection::PlaybackCandidate {
            source_id: source.to_string(),
            version_id: "1".to_string(),
            width,
            height,
            hdr: false,
            bitrate: 10,
            direct_play_rank: 0,
            locality: crate::locality::EndpointLocality::Lan,
        };
        let candidates = [copy("first", 3840, 2160), copy("second", 1920, 1080)];
        let mut probed = HashMap::from([
            ("first".to_string(), "first-raw".to_string()),
            ("second".to_string(), "second-raw".to_string()),
        ]);
        let selection = selection_for_winner(
            versions_of(&candidates),
            &mut probed,
            &candidates[1],
            &catalog_item("first:title", "movie", 1, false),
            crate::player::choose(crate::player::PlayerKind::External, &Ok(())),
            PlayDestination::DecidedAtLaunch,
        )
        .unwrap_or_else(|_| panic!("the winner is selected"));
        assert_eq!(
            (
                selection.source_id.as_str(),
                selection.raw_item_key.as_str(),
                selection.version_id.as_deref(),
                selection.item.rating_key.as_str(),
                selection.item.source_id.as_str(),
            ),
            ("second", "second-raw", Some("1"), "second:title", "second"),
            "the second server's copy, by the key it was probed with"
        );
    }

    #[test]
    fn a_failed_launch_keeps_the_previous_record() {
        let slot = std::sync::Mutex::new(published([observed_window_session(
            "earlier",
            crate::player::PlayerKind::External,
        )]));
        let mut side_effects = 0;
        let failed = PlaybackWindowSession {
            session_id: "failed".to_string(),
            player: crate::player::PlayerKind::External,
            observation: playback::WindowStateObservation::default(),
        };
        let result = publish_started_play(
            Err::<(), _>("spawn failed".to_string()),
            &slot,
            failed,
            || side_effects += 1,
        );
        assert_eq!(result, Err("spawn failed".to_string()));
        assert_eq!(side_effects, 0, "a failed launch runs no side effect");
        {
            let current = slot.lock().unwrap();
            assert_eq!(current.latest().unwrap().session_id, "earlier");
            assert_eq!(
                inherited_window_state(&current).fullscreen,
                Some(true),
                "the next play still opens the way the last started play left it"
            );
        }

        let launched = PlaybackWindowSession {
            session_id: "launched".to_string(),
            player: crate::player::PlayerKind::External,
            observation: playback::WindowStateObservation::default(),
        };
        publish_started_play(Ok(()), &slot, launched, || side_effects += 1).unwrap();
        assert_eq!(side_effects, 1);
        assert_eq!(
            slot.lock().unwrap().latest().unwrap().session_id,
            "launched"
        );
    }

    #[test]
    fn playback_end_waits_until_the_start_record_boundary_opens() {
        let gate = std::sync::Arc::new(PlayStartGate::default());
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (passed_tx, passed_rx) = std::sync::mpsc::channel();
        let waiter_gate = gate.clone();
        let waiter = std::thread::spawn(move || {
            entered_tx.send(()).unwrap();
            passed_tx.send(waiter_gate.wait_succeeded()).unwrap();
        });

        entered_rx.recv().unwrap();
        assert!(
            passed_rx
                .recv_timeout(std::time::Duration::from_millis(50))
                .is_err(),
            "the end callback crossed the closed start-record boundary"
        );
        gate.succeed();
        assert!(passed_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("the successful boundary releases the end callback"));
        waiter.join().unwrap();
    }

    #[test]
    fn failed_playback_releases_the_start_gate_without_authorizing_end_work() {
        let gate = PlayStartGate::default();
        gate.fail();
        assert!(!gate.wait_succeeded());
        gate.succeed();
        assert!(
            !gate.wait_succeeded(),
            "a late success cannot revive a failed launch"
        );
    }

    #[test]
    fn playback_advance_joins_only_matching_eof_and_tracker_sessions() {
        let advance = PlaybackAdvance::default();
        advance.mark_eof("old".to_string());
        advance.mark_ended(completion("new", "test:new"), |_| {});
        assert_eq!(advance.take_ready(), None);

        let mut completed = completion("old", "test:old");
        completed.watch_key = Some("plex:watch-owner".to_string());
        advance.mark_ended(completed.clone(), |_| {});
        assert_eq!(advance.take_ready(), Some(completed));
        assert_eq!(advance.take_ready(), None);
    }

    async fn completion_reports_in_either_order(eof_first: bool) {
        let advance = PlaybackAdvance::default();
        let mut completed = completion("ended", "test:episode");
        let mut reports = Vec::new();
        if eof_first {
            advance.mark_eof(completed.session_id.clone());
        }
        // The tracker snapshots EOF and reports immediately if it has not
        // arrived. The source guard pins this ownership to the real callback.
        let clean_eof = advance.saw_eof(&completed.session_id);
        completed.first_report_sent = !clean_eof;
        if completed.first_report_sent {
            reports.push(serde_json::json!({
                "sourceId": "test", "itemKey": "test:episode", "sessionId": "ended",
                "runOver": true, "failedToStart": false,
            }));
        }
        advance.mark_ended(completed, |report| reports.push(report));
        assert_eq!(reports.len(), usize::from(!eof_first));
        if !eof_first {
            assert!(advance.take_ready().is_none(), "an ordinary end only reports once");
            advance.mark_eof("ended".to_string());
        }
        let joined = tokio::time::timeout(Duration::from_secs(1), advance.next()).await.unwrap();
        assert_eq!(joined.first_report_sent, !eof_first);
        // This is the production dispatcher's admission and report decision,
        // with only the settings writer and emitter replaced.
        let admitted = admit_clean_completion_with(
            joined.clone(),
            |change| change(&mut config::AppConfig::default()),
            || reports.push(first_clean_end_report(&joined)),
        ).await.unwrap();
        assert!(admitted);
        assert_eq!(reports.len(), 1, "admission must leave exactly one first report");
        reports.push(clean_end_report(&joined, AfterCleanEnd::ContinuePlaying));
        assert_eq!(reports.len(), 2, "a clean completion has exactly two reports");
        assert!(reports[0].get("successor").is_none());
        assert_eq!(reports[1]["successor"], false);
        assert!(advance.take_ready().is_none());
    }

    #[tokio::test]
    async fn playback_advance_late_eof_gets_only_the_final_dispatcher_report() {
        completion_reports_in_either_order(false).await;
    }

    #[tokio::test]
    async fn playback_advance_eof_first_gets_both_dispatcher_reports() {
        completion_reports_in_either_order(true).await;
    }

    #[test]
    fn completion_report_ownership_stays_backend_only() {
        let mut completed = completion("ended", "test:episode");
        for sent in [false, true] {
            completed.first_report_sent = sent;
            assert_eq!(serde_json::to_value(&completed).unwrap(), serde_json::json!({
                "sessionId": "ended", "itemKey": "test:episode", "mediaType": "episode",
            }));
        }
    }

    fn reported_completion(session: &str) -> PlaybackCompletion {
        PlaybackCompletion {
            first_report_sent: true,
            ..completion(session, "test:episode")
        }
    }

    #[test]
    fn playback_advance_preserves_a_deferred_report_across_64_unjoinable_ends() {
        let advance = PlaybackAdvance::default();
        let deferred = completion("deferred", "test:episode");
        advance.mark_eof(deferred.session_id.clone());
        advance.mark_ended(deferred.clone(), |_| panic!("the dispatcher owns this report"));
        for index in 0..MAX_PLAYBACK_SIGNALS {
            advance.mark_ended(reported_completion(&format!("ordinary-{index}")), |_| {
                panic!("unjoinable ends must be evicted ahead of deferred work");
            });
        }
        assert_eq!(advance.signals.lock().unwrap().ended.len(), MAX_PLAYBACK_SIGNALS);
        assert!(!advance.signals.lock().unwrap().ended.iter()
            .any(|held| held.session_id == "ordinary-0"), "evict the oldest unjoinable end");
        assert_eq!(advance.take_ready(), Some(deferred));
        assert!(advance.take_ready().is_none());
    }

    #[test]
    fn playback_advance_preserves_a_joined_eof_across_64_unjoinable_sightings() {
        let advance = PlaybackAdvance::default();
        let deferred = completion("deferred", "test:episode");
        advance.mark_eof(deferred.session_id.clone());
        advance.mark_ended(deferred.clone(), |_| panic!("the dispatcher owns this report"));
        for index in 0..MAX_PLAYBACK_SIGNALS {
            advance.mark_eof(format!("unpaired-{index}"));
        }
        assert_eq!(advance.signals.lock().unwrap().eof.len(), MAX_PLAYBACK_SIGNALS);
        assert!(!advance.saw_eof("unpaired-0"), "evict the oldest unjoinable EOF");
        assert_eq!(advance.take_ready(), Some(deferred));
    }

    fn fill_joined_completions(advance: &PlaybackAdvance) {
        for index in 0..MAX_PLAYBACK_SIGNALS {
            let session = format!("joined-{index}");
            advance.mark_eof(session.clone());
            advance.mark_ended(completion(&session, "test:episode"), |_| {
                panic!("all held ends are still joinable");
            });
        }
    }

    fn assert_rescued_first_report(reports: &[serde_json::Value], session: &str) {
        assert_eq!(reports, &[serde_json::json!({
            "sourceId": "test", "itemKey": "test:episode", "sessionId": session,
            "runOver": false, "failedToStart": false,
        })], "an orphan must deliver exactly its owed first report, with no successor verdict");
    }

    #[test]
    fn playback_advance_delivers_the_report_when_a_joinable_end_must_be_evicted() {
        let advance = PlaybackAdvance::default();
        fill_joined_completions(&advance);
        let mut reports = Vec::new();
        advance.mark_ended(reported_completion("new"), |report| {
            assert!(advance.signals.try_lock().is_ok(), "emitting must not hold the join lock");
            reports.push(report);
        });
        assert_rescued_first_report(&reports, "joined-0");
        advance.mark_ended(reported_completion("new"), |report| reports.push(report));
        assert_rescued_first_report(&reports, "joined-0");
        for index in 1..MAX_PLAYBACK_SIGNALS {
            assert_eq!(advance.take_ready().unwrap().session_id, format!("joined-{index}"));
        }
        assert!(advance.take_ready().is_none(), "the evicted end cannot be dispatched again");
    }

    #[test]
    fn playback_advance_keeps_an_eof_orphan_until_the_next_tracker_end() {
        // Exercise both ways the next handoff can meet the orphan: evict it
        // from a full ended queue, or retain it after the dispatcher took one.
        for take_one in [false, true] {
            let advance = PlaybackAdvance::default();
            fill_joined_completions(&advance);
            advance.mark_eof("new".to_string());
            assert!(!advance.saw_eof("joined-0"), "all were joinable: evict the oldest EOF");
            assert!(advance.signals.lock().unwrap().ended.iter()
                .any(|held| held.session_id == "joined-0" && !held.first_report_sent),
                "the EOF watcher must retain the owed report until a tracker can emit it");
            if take_one {
                assert_eq!(advance.take_ready().unwrap().session_id, "joined-1");
            }
            let mut reports = Vec::new();
            advance.mark_ended(completion("new", "test:episode"), |report| {
                assert!(advance.signals.try_lock().is_ok(), "emitting must not hold the join lock");
                reports.push(report);
            });
            assert_rescued_first_report(&reports, "joined-0");
            advance.mark_ended(completion("new", "test:episode"), |report| reports.push(report));
            assert_rescued_first_report(&reports, "joined-0");
            if take_one {
                assert!(advance.signals.lock().unwrap().ended.iter()
                    .any(|held| held.session_id == "joined-0" && held.first_report_sent),
                    "a retained orphan must not owe its first report a second time");
            }
        }
    }

    #[tokio::test]
    async fn playback_advance_reports_an_eof_evicted_between_the_sighting_and_tracker_end() {
        let advance = PlaybackAdvance::default();
        advance.mark_eof("ended".to_string());
        assert!(advance.saw_eof("ended"));
        let completed = completion("ended", "test:episode");
        for index in 0..MAX_PLAYBACK_SIGNALS {
            advance.mark_eof(format!("unpaired-{index}"));
        }
        assert!(!advance.saw_eof("ended"));
        let mut reports = Vec::new();
        advance.mark_ended(completed, |report| {
            assert!(advance.signals.try_lock().is_ok());
            reports.push(report);
        });
        assert_rescued_first_report(&reports, "ended");
        // If a sighting arrives again, ownership follows the retained end and
        // admission must not repeat the eviction's first report either.
        advance.mark_eof("ended".to_string());
        let joined = advance.take_ready().unwrap();
        assert!(joined.first_report_sent);
        assert!(admit_clean_completion_with(
            joined.clone(),
            |change| change(&mut config::AppConfig::default()),
            || reports.push(first_clean_end_report(&joined)),
        ).await.unwrap());
        assert_rescued_first_report(&reports, "ended");
    }

    #[tokio::test]
    async fn clean_completion_first_refresh_reads_after_the_admission_write() {
        let dir = std::env::temp_dir().join(format!("vela-clean-refresh-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let lock_path = dir.join("config.lock");
        let mut completed = completion("ended", "test:episode");
        completed.watch_key = Some("test:watch-owner".to_string());
        let mut episode = catalog_item(&completed.item_key, "episode", 1, false);
        episode.watch_key = completed.watch_key.clone();
        config::update_at(&path, &lock_path, |cfg| {
            crate::recents::record_play_start(cfg, episode, false, "ended".to_string(), 10);
            Ok(())
        }).unwrap();

        let (write_entered, writing) = tokio::sync::oneshot::channel();
        let (release_write, may_write) = std::sync::mpsc::channel();
        let (refreshed, local_reads) = tokio::sync::oneshot::channel();
        let write_path = path.clone();
        let read_path = path.clone();
        let dispatch = tokio::spawn(admit_clean_completion_with(
            completed,
            move |change| {
                write_entered.send(()).unwrap();
                // Hold admission before it takes any config lock. A refresh
                // published too early can therefore read both old lists at once.
                may_write.recv_timeout(Duration::from_secs(5)).unwrap();
                config::update_at(&write_path, &lock_path, change)
            },
            move || {
                // The two local Home commands can answer immediately, even
                // while get_hubs/the server's played-state write is still pending.
                let recents = crate::recents::list(&config::load_unmigrated_at(&read_path).unwrap());
                let tombstones = config::load_unmigrated_at(&read_path).unwrap().hidden_from_continue;
                refreshed.send((recents, tombstones)).unwrap();
            },
        ));
        let (recents, tombstones) = tokio::time::timeout(Duration::from_secs(10), async {
            writing.await.unwrap();
            let before = config::load_unmigrated_at(&path).unwrap();
            assert_eq!(crate::recents::list(&before).len(), 1);
            assert!(before.hidden_from_continue.is_empty());
            release_write.send(()).unwrap();
            assert!(dispatch.await.unwrap().unwrap());
            local_reads.await.unwrap()
        }).await.expect("admission and its refresh must finish after the write is released");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(recents.is_empty(), "the first refresh read recents before admission");
        for key in ["test:episode", "test:watch-owner"] {
            assert!(tombstones.iter().any(|hidden| hidden == key),
                "the first refresh read tombstones before admission: missing {key}");
        }
    }

    #[tokio::test]
    async fn clean_completion_refreshes_once_after_a_failed_or_rejected_admission() {
        // The page hears of every end, as it did from the tracker: a failed
        // write, or a newer session that owns the item, still releases the
        // first refresh, once, after the attempt.
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        let refreshes = Arc::new(AtomicUsize::new(0));
        let after_attempt = |attempted: &Arc<AtomicBool>| {
            let (attempted, refreshes) = (attempted.clone(), refreshes.clone());
            move || {
                assert!(attempted.load(SeqCst), "the refresh went out before admission was tried");
                refreshes.fetch_add(1, SeqCst);
            }
        };

        let attempted = Arc::new(AtomicBool::new(false));
        let tried = attempted.clone();
        let failed = admit_clean_completion_with(
            completion("ended", "test:episode"),
            move |_| {
                tried.store(true, SeqCst);
                Err("write failed".to_string())
            },
            after_attempt(&attempted),
        ).await;
        assert_eq!(failed, Err("write failed".to_string()));
        assert_eq!(refreshes.load(SeqCst), 1, "a failed admission still refreshes, once");

        let attempted = Arc::new(AtomicBool::new(false));
        let tried = attempted.clone();
        let rejected = admit_clean_completion_with(
            completion("ended", "test:episode"),
            move |change| {
                tried.store(true, SeqCst);
                let mut cfg = config::AppConfig::default();
                crate::recents::record_play_start(
                    &mut cfg, catalog_item("test:episode", "episode", 1, false),
                    false, "newer".to_string(), 20,
                );
                change(&mut cfg)
            },
            after_attempt(&attempted),
        ).await;
        assert_eq!(rejected, Ok(false));
        assert_eq!(refreshes.load(SeqCst), 2, "a superseded admission still refreshes, once");
    }

    // pc-2: the tracker's end says whether a clean end of file was seen for
    // exactly its session, and that sighting lasts until the two are joined.
    #[test]
    fn playback_advance_says_whether_a_clean_end_was_seen_for_a_session() {
        let advance = PlaybackAdvance::default();
        assert!(!advance.saw_eof("one"));
        advance.mark_eof("one".to_string());
        assert!(advance.saw_eof("one"));
        assert!(!advance.saw_eof("other"));
        advance.mark_ended(completion("one", "test:one"), |_| {});
        assert!(advance.take_ready().is_some());
        assert!(!advance.saw_eof("one"), "joined, the sighting is gone");
    }

    // pc-2: which ends of a play end its run, by how the play ended. The
    // page leaves the run's fullscreen on these and only these.
    #[test]
    fn an_end_is_the_end_of_the_run_only_when_it_is_not_clean_and_nothing_replaced_the_play() {
        // A clean end: the dispatcher decides what follows (a playlist's next
        // play, Continue Playing, or nothing), so the tracker's end does not.
        assert!(!end_is_run_over(true, Some("a"), "a"));
        // An error, a quit over mpv's socket, mpv dying: the play is still
        // the active one, and nothing follows it.
        assert!(end_is_run_over(false, Some("a"), "a"));
        // A step-down or any other replacement installs the new play before
        // the old one is stopped: the old one's end is not the run's.
        assert!(!end_is_run_over(false, Some("b"), "a"));
        assert!(!end_is_run_over(true, Some("b"), "a"));
        // No play is active (a replacement that failed to start has been
        // taken back): nothing follows.
        assert!(end_is_run_over(false, None, "a"));
    }

    #[test]
    fn conditional_play_rejects_only_a_stale_expected_session() {
        assert!(expected_session_matches(Some("current"), None));
        assert!(expected_session_matches(Some("current"), Some("current")));
        assert!(!expected_session_matches(Some("newer"), Some("old")));
        assert!(!expected_session_matches(None, Some("old")));
    }

    #[test]
    fn session_comparison_rejects_a_stale_dispatcher() {
        let cursor = PlaylistCursor {
            owner: PlaylistOwner::Vela,
            playlist_id: "p".to_string(),
            entry_id: "entry".to_string(),
            index: 1,
            session_id: "new".to_string(),
        };
        assert!(cursor_matches_session(Some(&cursor), "new"));
        assert!(!cursor_matches_session(Some(&cursor), "old"));
        assert!(!cursor_matches_session(None, "new"));
    }

    #[test]
    fn next_playlist_position_tracks_the_stable_entry_across_edits() {
        let cursor = PlaylistCursor {
            owner: PlaylistOwner::Vela,
            playlist_id: "p".to_string(),
            entry_id: "current".to_string(),
            index: 1,
            session_id: "s".to_string(),
        };
        assert_eq!(
            next_playlist_index(["before", "current", "next"].into_iter(), 3, &cursor),
            2
        );
        assert_eq!(
            next_playlist_index(["current", "inserted", "next"].into_iter(), 3, &cursor),
            1,
            "a fresh store read keeps the stable current entry as its anchor"
        );
        assert_eq!(
            next_playlist_index(["before", "next"].into_iter(), 2, &cursor),
            1,
            "if the current entry was removed, its former index is the fallback"
        );
    }

    #[test]
    fn autocrop_defaults_only_missing_and_rejects_unknown_values() {
        assert_eq!(autocrop_from_config(Some("off")).unwrap(), "off");
        assert_eq!(autocrop_from_config(Some("manual")).unwrap(), "manual");
        assert_eq!(autocrop_from_config(Some("auto")).unwrap(), "auto");
        assert_eq!(autocrop_from_config(None).unwrap(), "off");
        assert!(autocrop_from_config(Some("")).is_err());
        assert!(autocrop_from_config(Some("AUTO")).is_err());
        assert!(autocrop_from_config(Some("on")).is_err());
    }

    #[test]
    fn continue_playing_defaults_only_missing_and_rejects_unknown_values() {
        assert_eq!(continue_playing_from_config(Some("off")).unwrap(), "off");
        assert_eq!(continue_playing_from_config(Some("on")).unwrap(), "on");
        assert_eq!(
            continue_playing_from_config(Some("only-tv")).unwrap(),
            "only-tv"
        );
        assert_eq!(continue_playing_from_config(None).unwrap(), "only-tv");
        assert!(continue_playing_from_config(Some("")).is_err());
        assert!(continue_playing_from_config(Some("ON")).is_err());
        assert!(continue_playing_from_config(Some("future-mode")).is_err());
    }

    #[test]
    fn playback_display_overrides_reject_invalid_saved_values() {
        let cfg = config::AppConfig {
            playback_display_resolution: Some("2160p".to_string()),
            playback_display_hdr: None,
            ..Default::default()
        };
        let normalized = playback_display_overrides(&cfg).unwrap();
        assert_eq!(normalized.resolution, Some(ResolutionOverride::P2160));
        assert_eq!(normalized.hdr, None);

        let invalid = config::AppConfig {
            playback_display_hdr: Some("future-hdr".to_string()),
            ..Default::default()
        };
        assert!(playback_display_overrides(&invalid).is_err());
    }

    #[test]
    fn next_episode_selects_the_following_episode_even_when_watched() {
        let context = episode_context("test:s1e1", "test:s1", 1, 1);
        let catalog = vec![(
            catalog_item("test:s1", "season", 1, false),
            vec![
                catalog_item("test:s1e1", "episode", 1, false),
                catalog_item("test:s1e2", "episode", 2, true),
                catalog_item("test:s1e3", "episode", 3, false),
            ],
        )];
        assert_eq!(
            choose_next_episode(&context, &catalog).map(|item| item.rating_key),
            Some("test:s1e2".to_string())
        );
    }

    #[test]
    fn next_episode_rolls_into_the_next_season() {
        let context = episode_context("test:s1e2", "test:s1", 2, 1);
        let catalog = vec![
            (
                catalog_item("test:s1", "season", 1, false),
                vec![
                    catalog_item("test:s1e1", "episode", 1, false),
                    catalog_item("test:s1e2", "episode", 2, false),
                ],
            ),
            (
                catalog_item("test:s2", "season", 2, false),
                vec![catalog_item("test:s2e1", "episode", 1, false)],
            ),
        ];
        assert_eq!(
            choose_next_episode(&context, &catalog).map(|item| item.rating_key),
            Some("test:s2e1".to_string())
        );
    }

    #[test]
    fn next_episode_stops_at_the_end_of_the_show_without_repeating() {
        let context = episode_context("test:s1e1", "test:s1", 1, 1);
        let catalog = vec![(
            catalog_item("test:s1", "season", 1, false),
            vec![catalog_item("test:s1e1", "episode", 1, false)],
        )];
        assert_eq!(
            choose_next_episode(&context, &catalog).map(|item| item.rating_key),
            None
        );
    }

    #[test]
    fn next_episode_skips_specials_when_the_run_started_in_a_normal_season() {
        let context = episode_context("test:s1e1", "test:s1", 1, 1);
        let catalog = vec![
            (
                catalog_item("test:s1", "season", 1, false),
                vec![catalog_item("test:s1e1", "episode", 1, false)],
            ),
            (
                catalog_item("test:specials", "season", 0, false),
                vec![catalog_item("test:sp1", "episode", 1, false)],
            ),
            (
                catalog_item("test:s2", "season", 2, false),
                vec![catalog_item("test:s2e1", "episode", 1, false)],
            ),
        ];
        assert_eq!(
            choose_next_episode(&context, &catalog).map(|item| item.rating_key),
            Some("test:s2e1".to_string())
        );
    }

    #[test]
    fn next_episode_honors_specials_when_the_run_started_there() {
        let context = episode_context("test:sp2", "test:specials", 2, 0);
        let catalog = vec![
            (
                catalog_item("test:specials", "season", 0, false),
                vec![
                    catalog_item("test:sp1", "episode", 1, false),
                    catalog_item("test:sp2", "episode", 2, false),
                ],
            ),
            (
                catalog_item("test:s1", "season", 1, false),
                vec![catalog_item("test:s1e1", "episode", 1, false)],
            ),
        ];
        assert_eq!(
            choose_next_episode(&context, &catalog).map(|item| item.rating_key),
            Some("test:s1e1".to_string())
        );
    }

    // The play path hands the player only the ranges the user enabled. Without
    // this filter the script would receive a credits range while credits are
    // Off and skip something the user chose to watch.
    #[test]
    fn only_enabled_marker_kinds_reach_the_player() {
        use crate::config::SkipPolicy;
        use crate::source::{MarkerKind, MediaMarker};

        let range = |kind, start_ms| MediaMarker {
            kind,
            start_ms,
            end_ms: start_ms + 1_000,
        };
        let all = [
            range(MarkerKind::Intro, 1_000),
            range(MarkerKind::Credits, 2_000),
            range(MarkerKind::Commercial, 3_000),
        ];

        let policies = SkipPolicies {
            intro: SkipPolicy::Button,
            credits: SkipPolicy::Off,
            commercial: SkipPolicy::Autoskip,
        };
        assert!(policies.any_enabled(), "markers are requested at all");
        let kept: Vec<MarkerKind> = all
            .iter()
            .filter(|marker| !skip_policy_for(marker.kind, &policies).is_off())
            .map(|marker| marker.kind)
            .collect();
        assert_eq!(
            kept,
            vec![MarkerKind::Intro, MarkerKind::Commercial],
            "the disabled kind must not reach the player"
        );

        let none = SkipPolicies {
            intro: SkipPolicy::Off,
            credits: SkipPolicy::Off,
            commercial: SkipPolicy::Off,
        };
        assert!(
            !none.any_enabled(),
            "with every kind off the server is never asked for markers"
        );
        assert!(
            all.iter()
                .all(|marker| skip_policy_for(marker.kind, &none).is_off()),
            "with every kind off nothing survives the filter"
        );
    }

    #[test]
    fn validate_sort_accepts_every_field_direction_and_rejects_unknown_values() {
        for field in [
            "titleSort",
            "year",
            "addedAt",
            "episodeAddedAt",
            "originallyAvailableAt",
            "rating",
            "lastViewedAt",
        ] {
            for direction in ["asc", "desc"] {
                let sort = format!("{field}:{direction}");
                assert!(
                    validate_sort(Some(sort.clone())).is_ok(),
                    "{sort} must be explicitly allowed"
                );
            }
        }
        assert!(validate_sort(None).unwrap().is_none());
        for invalid in ["unknown:desc", "year:sideways", "year", "year:asc:extra"] {
            assert!(
                validate_sort(Some(invalid.to_string())).is_err(),
                "{invalid} must stay rejected"
            );
        }
    }

    #[test]
    fn merged_sort_availability_is_field_based_and_direction_closed() {
        for field in [
            "titleSort",
            "year",
            "addedAt",
            "originallyAvailableAt",
            "lastViewedAt",
        ] {
            for direction in ["asc", "desc"] {
                assert!(merged_sort_available(&format!("{field}:{direction}")));
            }
        }
        for unavailable in [
            "episodeAddedAt:asc",
            "episodeAddedAt:desc",
            "rating:asc",
            "rating:desc",
            "year:sideways",
        ] {
            assert!(!merged_sort_available(unavailable));
        }
    }

    #[test]
    fn page_size_is_clamped() {
        assert_eq!(clamp_page_size(0), 1);
        assert_eq!(clamp_page_size(60), 60);
        assert_eq!(clamp_page_size(500), MAX_PAGE_SIZE);
    }

    #[test]
    fn section_type_allowlist_includes_video() {
        assert!(validate_section_type("movie").is_ok());
        assert!(validate_section_type("show").is_ok());
        assert!(validate_section_type("video").is_ok());
        assert!(validate_section_type("photo").is_err());
    }

    #[test]
    fn weak_pin_uses_plex_link_url() {
        assert_eq!(plex_link_url("ABCD"), "https://plex.tv/link/?pin=ABCD");
    }

    #[test]
    fn plex_link_mints_a_fresh_nonlegacy_source_id_each_time() {
        let server = linked_server("Home", "machine-a");
        let first = plex_source_config("token".into(), "client".into(), &server).unwrap();
        let second = plex_source_config("token".into(), "client".into(), &server).unwrap();

        assert!(first.id.starts_with("plex-"));
        assert_ne!(first.id, "plex");
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn plex_link_persists_credentials_endpoint_and_machine_together() {
        let server = linked_server("Home", "machine-a");
        let cfg = plex_source_config("secret-token".into(), "device-a".into(), &server).unwrap();

        assert_eq!(cfg.kind, "plex");
        assert_eq!(cfg.name, "Home");
        assert_eq!(cfg.base_url, "https://machine-a.plex.direct:32400");
        assert_eq!(cfg.access_token.as_deref(), Some("secret-token"));
        assert_eq!(cfg.device_id.as_deref(), Some("device-a"));
        assert_eq!(cfg.machine_identifier.as_deref(), Some("machine-a"));
        assert!(plex::build_source(&cfg).is_ok());
    }

    #[test]
    fn plex_link_refuses_an_unpinned_server() {
        let server = linked_server("Unknown", "");
        assert!(plex_source_config("token".into(), "client".into(), &server).is_err());
    }

    #[test]
    fn plex_link_refuses_a_non_https_server() {
        let mut server = linked_server("Home", "machine-a");
        server.scheme = "http".to_string();
        server.uri = "http://machine-a.example:32400".to_string();
        assert!(plex_source_config("token".into(), "client".into(), &server).is_err());
    }

    #[test]
    fn plex_link_refuses_a_relay_server() {
        let mut server = linked_server("Relay", "machine-a");
        server.relay = true;
        assert!(plex_source_config("token".into(), "client".into(), &server).is_err());
    }

    #[test]
    fn plex_server_picker_returns_names_and_ids_but_never_credentials() {
        let session = PlexLinkSession::ChooseServer {
            created_at: Instant::now(),
            client_identifier: "private-client".to_string(),
            token: "private-token".to_string(),
            servers: vec![linked_server("Home", "machine-a")],
        };

        let value = serde_json::to_value(session.response()).unwrap();
        let rendered = value.to_string();
        assert_eq!(value["status"], "chooseServer");
        assert_eq!(value["servers"][0]["name"], "Home");
        assert_eq!(value["servers"][0]["machineIdentifier"], "machine-a");
        assert!(!rendered.contains("private-token"));
        assert!(!rendered.contains("private-client"));
    }

    #[test]
    fn plex_link_poll_statuses_match_the_frontend_contract() {
        let pending = serde_json::to_value(LinkPollDto::Pending).unwrap();
        let connected = serde_json::to_value(LinkPollDto::Connected {
            source: SourceDto {
                id: "plex-one".to_string(),
                name: "Home".to_string(),
                kind: "plex".to_string(),
            },
        })
        .unwrap();

        assert_eq!(pending["status"], "pending");
        assert_eq!(connected["status"], "connected");
        assert_eq!(connected["source"]["id"], "plex-one");
    }

    #[test]
    fn plex_server_selection_matches_the_exact_machine() {
        let servers = vec![
            linked_server("Home", "machine-a"),
            linked_server("Remote", "machine-b"),
        ];

        assert_eq!(
            server_for_machine(&servers, "machine-b").unwrap().name,
            "Remote"
        );
        assert!(server_for_machine(&servers, "machine-c").is_err());
    }

    #[test]
    fn one_reachable_plex_server_connects_without_a_picker() {
        let decision = decide_reachable_servers(vec![linked_server("Home", "machine-a")]).unwrap();
        let ReachableServerDecision::Connect(server) = decision else {
            panic!("one server must connect directly");
        };
        assert_eq!(server.machine_identifier, "machine-a");
    }

    #[test]
    fn several_reachable_plex_servers_require_a_picker() {
        let decision = decide_reachable_servers(vec![
            linked_server("Home", "machine-a"),
            linked_server("Remote", "machine-b"),
        ])
        .unwrap();
        let ReachableServerDecision::Choose(servers) = decision else {
            panic!("several servers must wait for a choice");
        };
        assert_eq!(servers.len(), 2);
    }

    #[test]
    fn no_reachable_plex_server_fails_linking() {
        assert!(decide_reachable_servers(Vec::new()).is_err());
    }

    #[test]
    fn removing_one_plex_source_preserves_the_other() {
        let mut cfg = ConnectionsConfig {
            sources: vec![source_config("plex-a"), source_config("plex-b")],
        };

        remove_source_config(&mut cfg, "plex-a").unwrap();

        assert_eq!(cfg.sources.len(), 1);
        assert_eq!(cfg.sources[0].id, "plex-b");
        assert_eq!(cfg.sources[0].access_token.as_deref(), Some("token-plex-b"));
    }

    #[test]
    fn plex_link_sessions_expire_in_memory() {
        let now = Instant::now();
        let mut sessions = PlexLinkSessions::new();
        sessions.insert(
            "expired".to_string(),
            connected_session(now - PLEX_LINK_SESSION_TTL - Duration::from_secs(1), "old"),
        );
        sessions.insert("fresh".to_string(), connected_session(now, "new"));

        prune_link_sessions(&mut sessions, now);

        assert!(!sessions.contains_key("expired"));
        assert!(sessions.contains_key("fresh"));
    }

    #[test]
    fn plex_link_sessions_evict_the_oldest_at_the_bound() {
        let now = Instant::now();
        let mut sessions = PlexLinkSessions::new();
        for index in 0..MAX_PLEX_LINK_SESSIONS {
            sessions.insert(
                format!("pin-{index}"),
                connected_session(
                    now - Duration::from_secs((MAX_PLEX_LINK_SESSIONS - index) as u64),
                    &format!("source-{index}"),
                ),
            );
        }

        insert_link_session(
            &mut sessions,
            "new-pin".to_string(),
            connected_session(now, "new-source"),
        );

        assert_eq!(sessions.len(), MAX_PLEX_LINK_SESSIONS);
        assert!(!sessions.contains_key("pin-0"));
        assert!(sessions.contains_key("new-pin"));
    }

    // Recents from a source that no longer exists (e.g. the removed
    // local/SMB/SSH family) must not surface — a hero card whose Play can
    // only error is a forbidden dead-end. The config entries themselves are
    // preserved; this is read-time filtering only.
    #[test]
    fn recents_from_removed_sources_are_filtered_at_read_time() {
        let mk = |key: &str, sid: &str| {
            let mut i = crate::source::ItemDto {
                rating_key: key.to_string(),
                title: key.to_string(),
                year: None,
                summary: None,
                duration_ms: None,
                media_type: Some("movie".into()),
                poster: None,
                series_poster: None,
                backdrop: None,
                view_offset_ms: None,
                played: None,
                last_watched_at_ms: None,
                added_at_ms: None,
                index: None,
                parent_index: None,
                grandparent_title: None,
                parent_title: None,
                parent_rating_key: None,
                grandparent_rating_key: None,
                provider_ids: vec![],
                backing: None,
                canonical_id: None,
                watch_key: None,
                detail_key: None,
                source_id: String::new(),
            };
            i.source_id = sid.to_string();
            i
        };
        let items = vec![
            mk("plex:1", "plex"),
            mk("local-abc:/x.mkv", "local-abc"),
            mk("jf:9", "jf"),
        ];
        let live = vec!["plex".to_string(), "jf".to_string()];
        let out = filter_live_recents(items, &live);
        let keys: Vec<_> = out.iter().map(|i| i.rating_key.as_str()).collect();
        assert_eq!(keys, vec!["plex:1", "jf:9"], "dead-source entry dropped");
    }
}

#[cfg(test)]
mod windows_player_choice_tests {
    #[test]
    fn windows_offers_the_same_video_player_choice_as_linux() {
        assert!(super::player_offered("windows"));
        assert!(super::player_offered("linux"));
        assert!(super::player_offered("macos"));
        assert!(!super::player_offered("ios"));
        // Label and experimental marking belong to the shared page.
        let page = include_str!("../../src/lib/Settings.svelte");
        assert!(page.contains("Vela's window"));
        assert!(page.contains("Experimental"));
    }
}
