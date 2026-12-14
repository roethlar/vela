# tvb-1 — Info loses the merged season

**Severity**: MEDIUM — a routine context menu action can replace every sibling and source choice with one row.
**Status**: Awaiting merge
**Branch**: fix/tv-browse-crop
**Commit**: 680868b0c221d65c040294fc7cf3b7af4ef409f2

## Evidence

At 7827bed, src/App.svelte openInfo supplies an episode seed with a
season key. src/lib/SeasonDetail.svelte lines 86–93 submit the seed's
episode copies and media type to get_children, which rejects a merged
parent of type episode. The fallback leaves just the selected episode.
This also affects merged episode seeds reached outside the season page.

## Approach

Select the existing row for Info inside the open season. When entering
from elsewhere, list the episode's parent seasons using the corresponding
copy keys. Preserve the sparse episode fallback and the source filter.

## Files changed

src/App.svelte, src/lib/SeasonDetail.svelte, tests/ui-foundation.test.mjs
and this finding record.

## Guard proof

node --test tests/ui-foundation.test.mjs passed 12/12. Svelte diagnostics
passed. With a mock Tauri transport, the mounted Svelte component requested
both parent seasons, selected a different face, displayed two servers on
the first row, selected the single-source second row through the Info
callback and played that episode. The first single-source proof missed the parent key in the fixture. Added that key so a spurious merged request fails the test.
At 095167d, separate mutations to callback dispatch, row wiring, parent
mapping, selected backing, source filtering, canonical ID and type each
failed the relevant episode Info test. Restored from the pin, 12/12 pass.

## Coder dispute

None.

## Known gaps

No live multi-server session.

## Reviewer comments

[Initial hunt](../tv-browse-crop-code.md), finding 1.
2026-12-14T07:17:05Z. Reviewer: Claude Code 2.1.346 / claude-fable-5-2 / xhigh / frontier.
8964fc804ce513c95b09e0c71bf92ca2caa72a66..97f26e51cb55c1067b800ae19d0cde47f9683ddb.
Accepted. File and pinned diff reads succeeded. In its own detached
worktree the reviewer reverted both Svelte files, saw both Info guards
fail, restored and passed 12/12. An extra file read of the temporary
runner outside the repository was denied. Repeat in a fresh session.
The reviewer also identified a selection race on long lists. Preserve
a new selection when the initial episode appears on a later page.
From outside the season only parents known via the seed can be listed.

2026-12-14T07:21:18Z. Reviewer: Claude Code 2.1.346 / claude-fable-5-2 / xhigh / frontier.
8964fc804ce513c95b09e0c71bf92ca2caa72a66..b7e67edc74b1c2743c30ba1e3eab68b8ff0363b0.
Fresh session accepted the fix including the race guard. Finding read,
pinned diff and complete repair diff succeeded, with no denials. The
full-branch output was truncated. Detached proof failed both Info tests
and the updated request-shape check against 758ee46, restored to 12/12
at the pin and cleaned up. The separate coder injection removing the
selection check also failed on the second page, then passed restored.

## Closeout

Accepted on the work branch. Integration and deletion await owner authority.
