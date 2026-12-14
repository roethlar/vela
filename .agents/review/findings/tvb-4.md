# tvb-4 — Single-copy shows lose the server error and page boundary

**Severity**: LOW — a reconnect prompt becomes a generic error, and slow shows can fail before the first page displays.
**Status**: Open
**Branch**: fix/tv-browse-crop
**Commit**: Pending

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

Pending. Exercise a single-server error and a paged success.

## Coder dispute

None.

## Known gaps

No live server session.

## Reviewer comments

[Choice hunt](../tv-browse-crop-code.md), finding 2. Verification pending.

## Closeout

Pending implementation and verification, then integration and deletion.
