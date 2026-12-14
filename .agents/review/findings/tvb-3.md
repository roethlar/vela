# tvb-3 — Heading links lose the source filter

**Severity**: MEDIUM — a saved choice can prevent playback on the server explicitly opened or overwrite another choice.
**Status**: In progress
**Branch**: fix/tv-browse-crop
**Commit**: e99adfb00e0e074f5b1b9af3011ddc41692f2bab

## Evidence

At c192e5b, src/lib/SeasonDetail.svelte lines 165–232 synthesize merged
identity for heading links even from a server-specific library.
In src-tauri/src/commands.rs lines 3643–3646 this makes override_keys
at 2192–2202 consult combined preferences. A Plex-only user who chose
Jellyfin in the combined view can get a missing-Jellyfin error here.

## Approach

Keep server-only parent links server-only. Preserve a real merged parent
with just one known copy.

## Files changed

src/lib/SeasonDetail.svelte, tests/ui-foundation.test.mjs and this record.

## Guard proof

node --test tests/ui-foundation.test.mjs passed 13/13. Exercise both
heading links with and without merged identity. Svelte diagnostics passed.
Individually forcing merged or unmerged identity, treating either parent
depth as universal and allowing a redundant link each failed the heading
test. After restoring from e99adfb all 13 tests passed.

## Coder dispute

None.

## Known gaps

No live server session.

## Reviewer comments

[Choice hunt](../tv-browse-crop-code.md), finding 1. Verification pending.

## Closeout

Pending implementation and verification, then integration and deletion.
