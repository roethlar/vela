# TV browsing and crop code review

All reviews use Claude Code 2.1.346 CLI, fable at xhigh (inline, session-only,
competitive by owner). Resolved IDs come from the result envelope.
No sensitive paths matched. The [plan review](openreview-2026-12-13-tv-browse-crop.md)
covers the approach separately.

## Matching, source labels, crop, shortcut

2026-12-14T06:57:10Z. Reviewer: Claude Code / claude-fable-5-2 / xhigh / frontier.
54df9299881581ffc9a69d2281748513900b04f6..2af91e9bf29e0c70634a4f4e3264655cf5b59724.
Repository read and all four pinned commit diffs succeeded, no denials.
Read-only hunt, no tests. The checkout advanced during the read.
Both candidates were confirmed against 7827bed and admitted as
[tvb-1](findings/tvb-1.md) and [tvb-2](findings/tvb-2.md).
No findings on f70d514, b317867 or 2af91e9.

## Persisted copy choices

2026-12-14T07:08:10Z. Reviewer: Claude Code / claude-fable-5-2 / xhigh / frontier.
2af91e9bf29e0c70634a4f4e3264655cf5b59724..c192e5be90f0242ef897cfb58aa30566814bfdc9.
Repository reads and pinned diff succeeded. No tests, no denials.
Both candidates admitted as [tvb-3](findings/tvb-3.md) and
[tvb-4](findings/tvb-4.md). No findings on source re-keying, explicit
reconciliation or the intentional retirement of ambiguous child keys.

## Result on the work branch

All four admitted findings were independently accepted. Each linked
record gives the exact pins, timestamp, capability proof, red and green
outcomes and remaining limits. Credentials and the owner's original media
were not required for these checks. The final code commit is 71d14cc,
unchanged through the last review at f9f08fc. Target main was 8964fc8.
The [plan](../plans/tv-browse-crop.md) records the local gate failures.
No merge, deletion, PR or CI dispatch was authorized. Branch integration
and cleanup remain open.
