# tvb-4 — Single-copy shows lose the server error and page boundary

**Severity**: LOW — a reconnect prompt becomes a generic error, and slow shows can fail before the first page displays.
**Status**: Awaiting merge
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

2026-12-14T07:33:26Z. Reviewer: Claude Code 2.1.346 / claude-fable-5-2 / xhigh / frontier.
8964fc804ce513c95b09e0c71bf92ca2caa72a66..f9f08fce4af8efb04d2aa248f78cccc92177cbef.
Accepted. Finding read and pinned branch diff succeeded. The branch
diff was truncated so the reviewer used the full repair diff and
repository reads. No denials. In its own detached worktree the reviewer
restored the prior routing condition and saw the single-copy test fail.
After restoration 1/1 passed and the tree was removed cleanly. The
other six regressions were injected by the coder. A removed server
uses the existing single-source unknown-source error.


## Closeout

Accepted on the work branch. Integration and deletion await owner authority.
