# TV browsing and black bars in Vela 1.0.68

## Scope and status

Draft, 2026-12-13. Branch `fix/tv-browse-crop` from `8964fc8`. The owner
requested implementation after at least 90% agreement with Claude Fable
5.2 at xhigh in openreview. Require agreement on every material change
before implementation. Verification, merge and branch deletion are pending.
Dispatch results are in the [review record](../review/openreview-2026-12-13-tv-browse-crop.md).

1. Combine matching seasons from different servers when browsing a merged
   show. Keep each real copy available through episode playback.
2. Open the show's episodes from Plex's All episodes card. Only a real
   selected episode can be played or modified. The report asks for the
   existing card to work. Scope it to the shows where Plex sends it,
   including merged shows. No new shortcut on unrelated surfaces.
3. Make external Automatic wait for usable playback after buffering or pause.
   Explain which bars Automatic can remove. Preserve the full picture.
   The owner confirmed on 2026-12-13 that only encoded bars should
   be removed. Leave window padding, aspect ratio, defaults and HDR
   protections alone. The original clip has not been verified.

No changes to top-level matching, selection policy, storage format,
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
* Apply the identity rules in `playback-source-policy.md` section 3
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
  `rank_backings` selects a face, use its parent keys too and retain
  the hierarchy canonical ID instead of recomputing a title/year key.
  Keep ambiguous siblings independently addressable. Preserve the
  existing override, detail and playback selection rules. Use the same
  merged children path for season browsing and next-episode selection.
* Use an explicit child namespace for the keys used by ranking, Play
  Version and automatic playback. Derive it from the child type and a
  deterministic serialization of sorted (source ID, child key) pairs.
  These are the same in browse and continuation even though the two
  callers construct different parent canonical IDs. Do not inherit an
  unrelated override via a bare provider ID, title or year. A changed
  set of copies can require reselecting a source. This includes partial
  results from a temporarily offline or slow server. A missing copy
  must not make a different item inherit its override. When the same set
  is back its original choice applies again. Leave saved settings
  and existing snapshots alone. Legacy child overrides have no safe
  automatic migration where they could refer to more than one title.

## 2. All episodes

Hiding the card would remove the reported action. A Plex-only request
for allLeaves could list its episodes cheaply, but would drop the other
copies in precisely the merged view in the report. Use the existing
hierarchy so the same episode has the same copies, preferred source and
watch behavior in both views. Support direct episode rows on shows
whose server skips the season level. Do not walk or fetch the marker.

The [Plex seasons XML example](https://www.plexopedia.com/plex-media-server/api/library/tvshows-seasons/) shows this shortcut without type or ratingKey. The captured card has a Plex badge. It opens generic item detail and
Play fails with “no reachable playable copy”. A Plex Directory with
an allLeaves key and no type or ratingKey becomes a generic directory
whose key is a path. `App.svelte` sends it to generic detail.
`source/plex.rs` requires numeric item IDs. Keep that validation.

* At the Plex children boundary recognize the allLeaves route belonging
  to the requested numeric show, independent of display language. Give
  the row an explicit non-playable type and an internal identity. Never
  follow a server-supplied URL. Keep the row in raw page accounting so
  it cannot truncate or shift the remaining seasons. Exclude it from
  real child matching and continuation. Render the action as a separate
  first card above the sequence of real seasons. Show it once per open show
  even when multiple Plex copies supply it. A regular season, including
  season zero, remains a season. When a Plex server is down, existing
  Plex-supplied shortcuts can disappear from a freshly loaded listing.
* Route that action in `App.svelte` from the current show crumb with its
  actual key, canonical ID and backings. Keep it out of item detail,
  Play, watched-state and playlist menus. Reuse `SeasonDetail.svelte`
  in a distinct all-episodes mode. Leave ordinary season navigation
  and single-episode fallback alone.
* Page the show's real seasons and each season's real episodes through
  `get_children` using that parent's own metadata. This keeps the
  source filter, merged copies and version choices and avoids a second
  server-specific episode aggregator. Traverse in season order, one
  parent at a time, publishing episodes progressively. Respect page
  counts, stop on non-advancing pages, discard late results after
  navigation and show partial failures even when some episodes loaded.
  Distinguish repeated episode numbers with season and episode labels.
  Show a clear empty state. Select the first episode and route actions
  through the actual selection. Preserve the show breadcrumb, links
  to real seasons, and Back to the original grid.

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
picture and the window. The dimensions on their own cannot establish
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
changes to embedded playback.

In `src/lib/Settings.svelte`, replace the promise that Automatic crops
every video with what happens at playback start. Explain that detection
looks for borders encoded in the video and a differently shaped window
can still have empty space. Retain the Manual control, HDR explanation
and warning. If the original has encoded bars that remain, isolate that
failure in the actual player before changing the detector.

## Verification and closeout

Use the verification entry points in `.agents/repo-guidance.md` for both
sides of the app. Design guards alongside each implementation, demonstrate
each failure with the regression present and restore from the fixed commit.
Record the actual platform coverage and remaining physical checks.
Use one commit with records and a cross-family code review per fix.
Follow `.agents/playbooks/git.md` for integration and cleanup.
