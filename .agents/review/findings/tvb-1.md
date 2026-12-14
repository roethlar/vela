# tvb-1 — Info loses the merged season

**Severity**: MEDIUM — a routine context menu action can replace every sibling and source choice with one row.
**Status**: In progress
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

[Initial hunt](../tv-browse-crop-code.md), finding 1. Verification pending.

## Closeout

Pending implementation and verification, then integration and deletion.
