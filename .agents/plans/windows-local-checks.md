# Restore the Windows verification baseline

## Scope and authority

2026-12-14. Following the [TV and crop work](tv-browse-crop.md) the
owner approved fixing the pre-existing Windows harness, Rust check
failures and dependency advisories, preserving coverage and keeping
checks local. Work on `fix/tv-browse-crop` from `2eb9c10`. No workflow
dispatch, release, merge or branch deletion. No changes to the owner's
settings, installed player or machine-wide policy.

1. Use the patched compatible dependency versions required by Cargo
   audit. Preserve Rust 1.89 and restrict lockfile churn to the fixes.
2. Let library tests run on Windows with the same Common Controls
   activation as the application. Test the actual platform launch
   arguments, supply a valid audit ACE fixture and compile test support
   on the platforms using it. Keep warnings fatal.
3. Make tests compare portable paths and logical source lines. Model
   a target platform explicitly where tests simulate a different OS.
   Keep native Windows coverage. Keep platform-specific checks on
   platforms with the required kernel facilities. Preserve the import
   watch, path, driver, mock-CA and resource guarantees.
4. Run the full local verification entry points in repo guidance,
   checking cold installs, line endings and original failure cases.
   Prove new guards by reintroducing each regression and restoring
   from the pinned fix. Review pinned slices with Claude. Record any
   coverage that requires another machine.

## Baseline evidence

Both main and the TV branch failed the same 66 frontend tests. An
isolated checkout of `2eb9c10` with LF line endings reduced that to 42
without changing the code. The rest include Windows path and URL
handling, POSIX-specific sockets and signals, and fixture assumptions.
Rust checks and advisory IDs appear in the linked plan.

## Additional local TV checks at 2eb9c10

- A temporary loopback fixture in an isolated checkout used the actual
  Plex XML, Jellyfin and Emby JSON clients, all-pages fetch, grouping
  and ranking. Twenty-one seasons became seven. A localized virtual
  shortcut sent despite the exclusion parameter disappeared. Six
  episode copies yielded three rows with three, two and one sources.
  Choosing Emby retained its own show and season parents. Disabling
  shortcut filtering, coordinate grouping and preference ranking each
  broke the expected assertion individually. Restoring the pin passed.
  This did not access an owner server or open the installed client.
- The Lua fixture passed with the installed LuaJIT 2.1 library.
  In headless external mpv with D3D11VA copy-back decoding of generated
  H.264, normal and 6.5-second paused starts both cropped a 1280 × 540
  frame to 960 × 540 at x=160. No crop fired while paused. This adds
  hardware decode coverage. The original stream and rendered HDR
  window remain unverified.

## Progress

Local repairs in progress.

- Updated cookie to 0.18.3, serde_json to 1.0.157, url to 2.5.9 and its required form_urlencoded to 1.2.3. The five vulnerabilities are gone from cargo audit, which still reports eleven warnings. Locked Rust 1.89 and stable checks passed.
