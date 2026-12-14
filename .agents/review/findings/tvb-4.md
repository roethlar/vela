# tvb-4 — Single-copy shows lose the server error and page boundary

**Severity**: LOW — a reconnect prompt becomes a generic error, and slow shows can fail before the first page displays.
**Status**: In progress
**Branch**: fix/tv-browse-crop
**Commit**: 71d14cc4cf27f6b9a488d028e7905234fb45f264

## Evidence

At c192e5b, src-tauri/src/commands.rs lines 3643–3646 send even one
combined-view backing to fetch_merged_children. Lines 3595–3608 impose
one 20-second deadline across all pages, then lose the error including
the reconnect signal used by src/lib/errors.ts.

## Approach

Fetch one backing's requested page directly and propagate its error.
Keep per-copy identity for combined-view children and preserve the
existing multi-server partial success policy.

## Files changed

src-tauri/src/commands.rs and this record.

## Guard proof

cargo +stable test --locked --lib hierarchy_ passed 10/10 with a
test-only Common Controls manifest. Fake sources exercised the command
implementation for an offline server, a surviving parent with a stale
face key, an offset within an unsorted list, and a source-filtered page.
Seven separate changes failed the single-copy test at 71d14cc. They
restored the all-pages path, routed the stale key, changed offset or
size, dropped backing or canonical ID, or marked a filtered page merged.
After each restore from the committed pin, the hierarchy suite returned
to 10/10 on the final run.

## Coder dispute

None.

## Known gaps

No live server session.

## Reviewer comments

[Choice hunt](../tv-browse-crop-code.md), finding 2. Verification pending.

## Closeout

Pending implementation and verification, then integration and deletion.
