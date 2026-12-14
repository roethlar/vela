# TV browsing and black bars in Vela 1.0.68

## Scope and status

Implemented on `fix/tv-browse-crop` from `8964fc8`, 2026-12-14.
The owner authorized implementation at 90% agreement. Claude Fable 5.2
at xhigh reached that threshold on `be05ed4` and the changes were
adopted in `54df929`. The local verification results below include
baseline failures. Integration into main and branch deletion remain
pending. No CI dispatch.
Dispatch results are in the [review record](../review/openreview-2026-12-13-tv-browse-crop.md).

No pending product decisions for this scope. The owner's instruction
to remove only encoded borders and the existing exact window-size
decision both stand. Resizing the window to match a stream would be a
separate change. The owner explicitly requested local checks only.
The capture's underlying video and Plex XML remain unverified.

1. Combine matching seasons from different servers when browsing a merged
   show. Keep each real copy available through episode playback.
2. The owner clarified on 2026-12-14 that the existing season page
   should show one row per episode, its source icons in the row and
   the source names in the selected episode's details. Suppress Plex's
   virtual All episodes row. Do not build another episode list.
3. Make external Automatic wait for usable playback after buffering or pause.
   Explain which bars Automatic can remove. Preserve the full picture.
   The owner confirmed on 2026-12-13 that only encoded bars should
   be removed. Leave window padding, aspect ratio, defaults and HDR
   protections alone. The original clip has not been verified.

No changes to top-level matching, player selection policy,
or the Apple ports. The captures show the UI. They do not include server responses or
source video frames. The Plex shortcut shape and the origin of the
black bars below are inferences.

## 1. Matching seasons

In the combined TV view the same show has seven Jellyfin seasons followed
by a Plex shortcut and seven Plex seasons. This order matches the sort
of indexed rows before missing indices in `commands.rs`. In
`src-tauri/src/plex_library.rs`, `PlexDir` loses the season number
and nested Guid entries. The conversion to `PlexVideo` sets the index
to None and GUIDs to an empty list. The children request also omits
`includeGuids`. Jellyfin retains IndexNumber and ProviderIds.

* Request GUIDs for Plex children. Preserve season indices (including
  Specials at zero) and provider IDs through Directory conversion and
  the existing source normalization. Missing or invalid numbers supply
  no coordinate. Never parse titles to recover numbers. Keep show and
  other directory identities unchanged.
* Amend the identity rules in `playback-source-policy.md` section 3
  inside the already merged parent only. In `dedup_hierarchy_children`,
  process real children in stable order independent of network timing.
  Match compatible provider IDs first. Reject conflicting values for
  the same provider, repeated sources in a group and wrong child types.
  When comparable IDs are missing, allow a complete season number or
  season and episode pair only for an unambiguous match across sources.
  A number alone cannot draw a third copy into either of two conflicting
  groups. Never merge two versions from one source. Preserve distinct
  rows when uncertain.
* Keep each backing's own parent chain and watch data. When
  `rank_backings` selects a face, use its parent keys too.
  Keep ambiguous siblings independently addressable. Preserve the
  existing override, detail and playback selection rules. Use the same
  merged children path for season browsing and next-episode selection.

### 1b. Persisted child choices, a separate commit after matching

* Adopt the final review's per-copy format. Extend the string map with
  one `vela-child-v1:<type>:<source>:<key>` entry per concrete backing
  pointing to the chosen source. Use actual namespaced keys, never parse
  the title or combine the copy set into a serialized key. Retain the
  hierarchy canonical ID for navigation in this commit. Child playback
  uses the already migrated backing list, independent of that ID.
  Top-level keys keep their old behavior. Do not import ambiguous legacy
  child title or provider keys. Those choices may need selecting again.
* Use the same per-copy lookup for ranking and play. Explicit Play
  Version writes all current members after successful selection. Ask
  remains one-shot. Keep source-filtered rows single-source. Preserve
  merged identity even when only one season copy answers. Re-key both
  map keys and values during source migration, retaining an already
  migrated destination on collision. Unrecognized keys stay intact.
* If a preferred source is missing, report it by name. If copies
  disagree, ask for an explicit selection through Play Version. Keep
  that action available on merged episodes down to one surviving
  copy. A deliberate selection updates current copies. A returning
  copy with a stale, conflicting choice requires a fresh selection.
  Clearing removes each current member. Preserve existing standalone
  and top-level behavior.

### Examples of the required behavior

| Situation | Outcome |
| --- | --- |
| Plex season 2 has no comparable ID and Jellyfin has one season 2 | One season with both server paths |
| Two episodes share a number but have conflicting TVDB IDs and a third has only that number | Three separate rows |
| Only one episode of a merged season is on both servers | Two icons on that row only |
| Server B was preferred on copies A and B but only A answers | Automatic play reports unavailable B |
| A and B previously had conflicting choices and now overlap | Require a deliberate choice and reconcile it on selection |
| A server changes ID during migration | The same choice follows it in settings, recents and playlists |

## 2. Only real seasons and episodes, with each episode's sources

The [Plex seasons XML example](https://www.plexopedia.com/plex-media-server/api/library/tvshows-seasons/)
shows the allLeaves shortcut without type or ratingKey. It becomes a
generic directory with a path for a key. `App.svelte` routes it to item
detail, where Play fails because `source/plex.rs` requires numeric IDs.
Keep that validation. The owner wants no separate All episodes view.

* Request `excludeAllLeaves=1` on Plex children. If the server ignores
  it, recognize the virtual Directory structurally by the allLeaves
  route for the requested numeric show, independent of display language.
  Never follow a server-supplied path. Preserve real season zero and
  real episodes, including shows without a season level.
* Keep all raw rows until the raw page length and next offset are known.
  Filter the shortcut before merging, sorting and presenting pages.
  Keep recognition inside the Plex adapter. For a single show page,
  collect all raw pages before slicing the filtered result if needed. This avoids shifting
  server offsets or reporting an early end when the shortcut fills a
  page slot. Keep ordinary single-season episode paging unchanged.
  The virtual row must never reach playback, menus or continuation.
* In `App.svelte`, pass the existing source name and kind lookups to
  `SeasonDetail.svelte`. Derive availability from each episode's own
  distinct backing source IDs, falling back to that row's source for
  single-source listings. Do not infer availability from the parent,
  the selected metadata server, or the entire connected server list.
* Render one existing `ServerLogo` per source on the episode row,
  with its name and kind available on hover and to assistive technology.
  Keep distinct servers of the same kind. Display each `ServerName` with
  its mark in the selected episode's details, including when only one
  copy exists. Update with selection even if metadata is pending or
  unavailable. Allow wrapping and keep progress and watched marks legible.
  Do not display internal keys or claim the listed server is online.
  Preserve source-specific browsing, Play Version, watch fan-out,
  navigation and automatic continuation. Never list a missing copy.

## 3. Encoded bars and window padding

**Expected outcome for the screenshot.** If this is a full 16:9 episode
in a wider window, the side bars should remain exactly as pictured.
The owner wants the entire active image and only encoded borders removed.
The fix for Automatic below addresses an independently reproduced failure.
It makes no claim that the screenshot shows that failure.

The 1337 × 595 capture has roughly 140 black pixels on each side of a
1057 × 595 picture. This fits a 16:9 frame shown in a wider window.
Filling that width without stretching would lose about 21% of its height.
The pixel geometry alone cannot show whether the borders are encoded.
`MpvWindow::opening` and `window_state_args` restore an exact windowed
size with `--geometry`, including on a change of aspect. That can cause
this kind of padding. The local saved size predates the capture and
matches neither its dimensions nor its aspect. It cannot establish the
window used for this play. Leave the deliberate exact-size contract in
`mpv-window-geometry.md` intact. No change to fullscreen or autofit.

Before attributing this capture to failed detection, establish the chosen
stream's encoded dimensions (for Plex, the matching media version's
width and height in `source/plex.rs`) and display aspect, including pixel
aspect and rotation. Compare the uncropped decoded frame to the active
picture and the window. For a reproduction, read mpv video-out-params,
video-crop and the OSD dimensions and margins on the same play. The dimensions on their own cannot establish
black pixels in the video. Neither the source file nor the specific
version is identified here. Leave that attribution open. The settings
text explains why empty space can remain.

### Separate fix for Automatic at playback startup

The owner identified external mpv, Automatic. On 2026-12-13 both
installed scripts matched the repo copies. Using the automatic arguments
from `player/launch.rs` with the default five-second delay, headless
mpv 0.41 loaded the companion script, detected the 960 × 540 picture at
x=160 in a generated 1280 × 540 file from both zero and two seconds in,
and cropped a 1280 × 720 file to 1280 × 544 at y=88. It left a full
960 × 540 frame alone. These files used software decoding. The original
stream, hardware path and rendered window have not been tested.

A separate failure reproduced in the same player with the same side bars.
Starting paused at zero through the five-second delay led to “Got empty
crop data.” After unpausing and playing for seven seconds the crop was
still empty. The manual binding then cropped to 960 × 540 at x=160.
Pausing about a second into playback did not reproduce the failure.
The defect also reproduced with no user pause. A loopback HTTP stream
sent the first 210000 bytes of the same padded FFV1 clip, then held
the rest until second nine. At seconds two and seven mpv reported
`pause=false`, `paused-for-cache=false`, `core-idle=true` and position
zero. The detector logged “No crop data.” At second 16 playback was
past seven seconds but the crop was empty. This is a plausible failure
on a slow server. It does not prove the original clip had encoded bars.

Fix the single automatic trigger in `src-tauri/resources/mpv-scripts/vela-autocrop.lua`.
It currently spends the only attempt on a wall-clock timer from file-loaded,
even when playback has yet to advance. Arm after playback starts or
restarts, defer during pause or initial buffering and give playback a
settling interval once it can advance. Check `core-idle` as well as
pause, both on state transitions and when the timer expires, since a
cache flag alone missed the stall. Once detection has started the stock
one-second sample can still be disrupted by a stall or dark scene. Do
not retry a crop automatically after that point. Keep the configurable delay,
fresh and resumed behavior, and at most one automatic attempt per file.
A manual crop, including a crop subsequently undone, cancels pending work.
Clear both waiting and timer state at file boundaries. Preserve the load
marker and the unmodified upstream script. No repeated detection or
changes to embedded playback. Whether the embedded timer also misses
a buffering stall is unverified and outside the external-player report.

In `src/lib/Settings.svelte`, replace the promise that Automatic crops
every video with what happens at playback start. Explain that detection
looks for borders encoded in the video and a differently shaped window
can still have empty space. Retain the Manual control, HDR explanation
and warning. If the original has encoded bars that remain, isolate that
failure in the actual player before changing the detector.

## Verification and closeout

The owner requested local checks only on 2026-12-14. Do not dispatch CI.
Use the verification entry points in `.agents/repo-guidance.md` for both
sides of the app. Design guards alongside each implementation, demonstrate
each failure with the regression present and restore from the fixed commit.
Record the actual platform coverage and remaining physical checks.
Use one commit with records and a cross-family code review per fix.
Follow `.agents/playbooks/git.md` for integration and cleanup.

## Implementation log

- 2026-12-14. Plex season fields and merged hierarchy matching. Use
  provider-connected groups, then unambiguous coordinates. A competing
  cut must remain separate. Keep each copy's parents when ranking a face.
  On Windows, 79 tests filtered by `plex_` and seven by `hierarchy_`
  passed using the library suite with a Common Controls v6 manifest.
  Regression injections and external code review pending.
- 2026-12-14. Episode availability on the season page uses each row's
  own copies, including a singleton. The selected detail shows server
  names independent of metadata loading. The 15 server-identity checks
  and Svelte diagnostics passed locally. No live server used.
- 2026-12-14. External Automatic waits out pause and idle startup.
  Real mpv 0.41, headless, default delay, installed upstream script
  with the changed companion. Paused through seven seconds and HTTP
  starved for nine seconds both now cropped to 960 × 540 at x=160.
  Resumed, full-frame and letterboxed clips behaved as expected.
  The Lua fixture passed inside mpv. No standalone LuaJIT or Lua 5.2.
  The original episode and a hardware-backed window remain unverified.
- 2026-12-14. Hide the Plex shortcut at the adapter. Request exclusion
  and page by real seasons if a server ignores the request. The four
  focused shortcut and paging tests passed, 83/83 for `plex_`.
  Individually removing the GUID request, season number and IDs failed
  the expected tests. All seven hierarchy tests passed after six red
  injections covering fallback, conflict, both parent keys, grouping
  and same-source ambiguity. The six episode UI mutations (deduplication,
  backing, fallback, row, selection and labeling) each failed the right
  guard. Restored server identity suite 15/15.
- 2026-12-14. Persist explicit choices under each actual episode copy,
  retain the unavailable-source error, and let Play Version choose a
  survivor. Re-key choices with their source. Eight hierarchy checks
  and the re-key guard passed, as did all 41 focused frontend tests
  (transcoding UI, server identity, UI foundation) and Svelte diagnostics.
  Seven shortcut/paging injections and seven Lua timing/cancellation
  injections each failed as intended before restoring the fixed commit.
- 2026-12-14. The saved-choice tests failed on separate mutations to
  lookup, ranking, disagreement, clearing, face preference, source key
  migration and destination collision handling. The menu guards also
  failed for a single-survivor rejection, missing wiring and an offer
  on containers. Tests passed after restoring the committed files.
- [Code review](../review/tv-browse-crop-code.md) identified four
  issues. The follow-up fixes preserve selection and the entire open
  list on Info, merge directly listed episodes by type and provider,
  preserve a server filter via the heading links, and keep native paging
  and errors with one parent. The [index](../review/index.md) links
  the regression proofs and independent review results.

## Local verification on Windows

2026-12-14, through code commit 71d14cc. The baseline was main at
8964fc8. These results leave the full verification gate failing.

- Node 26.12.1 and npm 12.2.3 passed the toolchain check. npm ci,
  production audit and npm run build passed, including the build layout
  check. Standalone Svelte diagnostics were clear. The server identity,
  UI foundation and transcoding UI suites passed all 44 tests.
- With mocked server calls, the mounted season component preserved
  combined and filtered heading routes. A merged seed selected the
  re-ranked episode, showed two source icons and both names even on
  metadata failure. Selecting the next row via Info switched to one
  name and played the right episode.
- npm run check failed on the same 66 named tests as the baseline.
  Before, 902 passed and 71 skipped. After, 908 passed and 73 skipped.
  Windows path handling, line endings and symlinks affect this suite.
  The Lua fixture ran separately inside mpv.
- Both locked Rust compilation checks passed, 1.89.0 and stable.
  On the unchanged Windows configuration cargo +stable test --locked
  still exited with 0xc0000139. Running the locked library tests with
  a test-only Common Controls v6 manifest gave 633 passes, up from 621,
  and the same two failures in the embedded launch expectation and
  Windows ACL test. No product manifest changes. Clippy with warnings
  denied reported five pre-existing unused items, down from six.
- Cargo audit reported five vulnerabilities in the unchanged lockfile,
  RUSTSEC-2026-0594 (cookie), 0649, 0650 and 0659 (serde_json) and
  0592 (url). Dependency upgrades are outside this change.
- No CI dispatch, Linux Wayland end-to-end run or cross-platform script.
  No original video, live library, rendered HDR window or hardware
  decode test. Manual checks remain for the owner's actual servers
  and clip. On the combined view, an old episode preference may need
  one explicit Play Version selection under the new copy-based keys.
