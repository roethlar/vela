# tvb-2 — Duplicate episodes on shows with no season level

**Severity**: LOW — affected servers can still list an episode twice despite identical provider IDs.
**Status**: In progress
**Branch**: fix/tv-browse-crop
**Commit**: Pending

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

## Coder dispute

None.

## Known gaps

No live seasonless server fixture.

## Reviewer comments

[Initial hunt](../tv-browse-crop-code.md), finding 2. Verification pending.

## Closeout

Pending implementation and verification, then integration and deletion.
