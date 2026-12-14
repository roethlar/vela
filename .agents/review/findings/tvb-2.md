# tvb-2 — Duplicate episodes on shows with no season level

**Severity**: LOW — affected servers can still list an episode twice despite identical provider IDs.
**Status**: In progress
**Branch**: fix/tv-browse-crop
**Commit**: ae539579ef4c4f7e8c191582622c5b5eae31cdfb

## Evidence

At 7827bed, src-tauri/src/commands.rs in dedup_hierarchy_children
around line 3422 sends direct episodes of a show to separate rows before
checking their shared provider IDs. Plex can return direct episodes.

## Approach

Admit these rows to provider matching, key provider groups by child type,
and leave number fallback disabled for direct episodes. Keep the source
and provider conflict checks.

## Files changed

src-tauri/src/commands.rs and this finding record.

## Guard proof

cargo +stable test --locked --lib hierarchy_ passed 9/9 using a test-only
Common Controls manifest. The direct-episode test covers shared IDs,
type collisions, conflicts, repeated sources and missing IDs under a show.
Five separate regressions failed hierarchy_direct_episodes_match_by_typed_provider_only.
Each removed a safeguard for direct-episode participation, type isolation,
number matching, repeated sources or provider conflicts. Restored from
ae53957 after each injection. All nine hierarchy tests passed again.

## Coder dispute

None.

## Known gaps

No live seasonless server fixture.

## Reviewer comments

[Initial hunt](../tv-browse-crop-code.md), finding 2. Verification pending.

## Closeout

Pending implementation and verification, then integration and deletion.
