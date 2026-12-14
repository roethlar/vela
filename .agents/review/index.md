# Review status

## TV browsing and crop

| ID | Impact | Status | Branch | Reviewer |
| --- | --- | --- | --- | --- |
| [tvb-1](findings/tvb-1.md) | MEDIUM · Info loses siblings | [v] | fix/tv-browse-crop | Claude Fable 5.2 xhigh |
| [tvb-2](findings/tvb-2.md) | LOW · duplicate direct episodes | [~] | fix/tv-browse-crop | Claude Fable 5.2 xhigh |
| [tvb-3](findings/tvb-3.md) | MEDIUM · heading loses server filter | [~] | fix/tv-browse-crop | Claude Fable 5.2 xhigh |
| [tvb-4](findings/tvb-4.md) | LOW · single server error hidden | [ ] | fix/tv-browse-crop | Claude Fable 5.2 xhigh |

## Earlier reviews

**Final round before the release of Vela 1.0.65, 2026-11-16 (closed 2026-11-16):** five codereview codex
hunts (called plainly; standard): four, one per slice, over
`7b17f63..c093289` (release engineering to `2ffbffe`), and a fifth over the
two commits that landed afterwards (`2ffbffe..c618d31`): `findings` in
each. Fourteen candidates, fourteen admitted, none declined, all repaired:
codex wrote each repair and the working agent's review closed it. A sixth
hunt, over the one commit that took Azure signing out of the release
workflow (`67de4aa..fc991a8`, the agent's own): one LOW finding about
records, corrected. A seventh, the Review step of the SvelteKit removal,
over that branch's whole change against `main` (`cce3848..a13be71`): one
LOW finding in a test guard, repaired on the branch. Record:
`.agents/review/codereview-2026-11-16-release.md`.

| ID    | Severity | Impact (one line) | Status | Commit | Reviewer |
|-------|----------|-------------------|--------|--------|----------|
| fr-1  | MEDIUM   | Changing one Settings control can save over another setting that is stored with it | `[x]` | `72270d8` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-2  | MEDIUM   | A Settings save that is refused after the dialog has closed is never shown | `[x]` | `88aa965` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-3  | MEDIUM   | The certificate checkbox can become usable while showing a value that was never loaded | `[x]` | `00693e5` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-4  | LOW      | The Settings tests pass when a choice saves its previous value | `[x]` | `1f3c4f5` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-5  | LOW      | Settings and the guide say a change of player waits for a restart; going back to mpv's own window does not | `[x]` | `861cc3f` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-6  | MEDIUM   | A right-click, or a track chosen, while a wheel command is unanswered is dropped with "The player is busy" | `[x]` | `e453ad1` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-7  | MEDIUM   | A long wheel burst adds up to a seek the player refuses, and all of it is lost | `[x]` | `0cd99a2` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-8  | LOW      | The volume can drift by one point near 0 and near 100 | `[x]` | `1f35c2b` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-9  | LOW      | The view's tests pass with several of its rules removed | `[x]` | `b7e2caa` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-10 | MEDIUM   | A Jellyfin start report whose answer was lost is sent again, and the server counts the play twice | `[x]` | `935e964` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-11 | MEDIUM   | A report's failure is logged with whatever the server put in its status line | `[x]` | `9d05964` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-12 | MEDIUM   | CI compiles the macOS app for one of the two architectures the release builds | `[x]` | `ceed9be` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-13 | LOW      | The guide says any value of `WEBKIT_DISABLE_DMABUF_RENDERER` rules out the embedded player; `0` and empty do not | `[x]` | `5e48e11` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-14 | MEDIUM   | The end-to-end judge let a play report its stop twice | `[x]` | `9171b2e` | codex/default/standard; codex wrote the repair; reviewed by the agent |
| fr-15 | LOW      | The records still told whoever releases to repair Azure signing, and said a run by hand signs everything | `[x]` | `88092f8` | codex/default/standard; records only, corrected by the agent |
| fr-16 | LOW      | The guard of the page's mount target accepted `data-id="app"` | `[x]` | `1dc3f62` | codex/default/standard; codex wrote the repair; reviewed by the agent |

**Player window review (mpv window state, size, the setting), 2026-11-14 (closed 2026-11-14):** three codereview codex
hunts, one per slice (called plainly; the host's codex config resolves to
gpt-6-astra @ max; standard), over `f1e0c9c..9815e10`: `findings` in each.
Seven candidates, seven admitted, none declined. Record:
`.agents/review/codereview-2026-11-14-player-window.md`.

| ID   | Severity | Impact (one line)                                                      | Status | Commit | Reviewer |
|------|----------|------------------------------------------------------------------------|--------|--------|----------|
| pw-1 | MEDIUM   | The copy is chosen for one screen and the window can open on another   | `[x]`  | `68d6211`, `7b34af2`, `52138d0`, `8526d28`, `eb2f1c2`, `c9e7245`..`79384d9` | codex/default/standard esc:T5(ceiling) |
| pw-2 | MEDIUM   | A play in the embedded player is ranked for the previous mpv window's screen | `[x]`  | `6bb2db6`, `577fe5b`, `2eb5626`, `fec6128`, `f9acc1f`, `1fa21c6`, `2b8c690`, `ec250c7` | codex/default/standard esc:T5(ceiling) |
| pw-3 | MEDIUM   | A width and a height never reported together can be carried as the window's size | `[x]`  | `2dd9eb7` | codex/default/standard |
| pw-4 | MEDIUM   | Quitting Vela waits, without limit, for the settings file to be written | `[x]`  | `5de1305` | codex/default/standard |
| pw-5 | MEDIUM   | An older play's window, or an earlier look at the current one, can be saved over a newer one | `[x]`  | `cbd93ae` | codex/default/standard |
| pw-6 | MEDIUM   | After a play in the embedded player, the next mpv window is treated as the first of the run again | `[x]`  | `55be8fc`, `0e5ea59` | codex/default/standard |
| pw-7 | LOW      | When saving the Player window setting fails, the control shows the choice that was not saved | `[x]`  | `ac25240`, `0ee2e0d`, `1430f2e`, `0cc2e03` | codex/default/standard esc:T5(ceiling); the last repair: codex wrote it; reviewed by the agent |
| pw-8 | MEDIUM   | The end-to-end scenario for the player window fails about one external run in four, and the parity verdict with it (the scenario's fault) | `[x]`  | `26660a9`, `71395c3` (the other scenarios), `0ae5b64`..`bb3b84e` | codex/default/standard esc:T5(ceiling) |
| pw-9 | MEDIUM   | When mpv ends before Vela has connected to it, the play's end is held back five seconds, and the next play of a full-screen run opens windowed | `[x]`  | `0b313a2`, `c861796` | codex wrote it; reviewed by the agent |

**Embedded player Slice 6 review (the parity tests), 2026-11-14 (closed 2026-11-14):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `ab95c49..ac3e563`: `findings`. Eight candidates, eight
admitted, none declined. Record:
`.agents/review/codereview-2026-11-14-embedded-parity.md`.

| ID   | Severity | Impact (one line)                                                      | Status | Commit | Reviewer |
|------|----------|------------------------------------------------------------------------|--------|--------|----------|
| pa-1 | MEDIUM   | The automatic-skip test passes by ordinary playback, without a skip    | `[x]`  | `25287b6`, `17d415f`, `343707b`, `da7ef27`, `716abc6`, `9dfad5e`, `8ed9acb` | codex/default/standard esc:T5(ceiling) |
| pa-2 | MEDIUM   | The external player's cropping is tested in automatic mode only; the row says off, manual, auto | `[x]`  | `9bcdfbc`, `a9ed237`, `2a42345` | codex/default/standard |
| pa-3 | MEDIUM   | Half of a split row can be deleted and the guard still says the plan's list is all there | `[x]`  | `ddbb743` | codex/default/standard |
| pa-4 | MEDIUM   | A timer started through Node's timer modules is not seen by the import watch | `[x]`  | `c294a09`, `be3f1f4`, `cc85c2d` | codex/default/standard esc:T5(ceiling); closed as it stands by the owner, 2026-11-14 |
| pa-5 | MEDIUM   | The verdict takes a known failure that was skipped for one that failed | `[x]`  | `115cbaa`, `dbb91b4`, `0d8ccbd`, `bf86854` | codex/default/standard esc:T5(ceiling); closed as it stands by the owner, 2026-11-14 |
| pa-6 | MEDIUM   | A run can say it built the app it ran when it built elsewhere and ran an older binary | `[x]`  | `f00cdc4`, `8cf3a05`, `3d2ecca` | codex/default/standard esc:T5(ceiling); the last repair: codex wrote it; reviewed by the agent |
| pa-7 | MEDIUM   | Nothing checks that Plex is told the play has stopped                  | `[x]`  | `17d9a81`, `7e1dda5`, `f07fd8c`, `4906831`, `d504a1e`, `c618d31` | codex/default/standard esc:T5(ceiling); closed as it stood by the owner, 2026-11-14; the last round's comments repaired 2026-11-16: codex wrote it; reviewed by the agent |
| pa-8 | LOW      | A name every object has, such as toString, is accepted as a test-only route | `[x]`  | `ade0278` | codex/default/standard |

**Embedded player, packaging review, 2026-11-14 (closed 2026-11-14, all six verified):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `2f0d191..4b8293e`: `findings`. Six candidates, six
admitted, none declined. Record:
`.agents/review/codereview-2026-11-14-libmpv-packaging.md`.

| ID   | Severity | Impact (one line)                                                      | Status | Commit | Reviewer |
|------|----------|------------------------------------------------------------------------|--------|--------|----------|
| pk-1 | HIGH     | Checking an AppImage runs it                                           | `[x]`  | `53f2ecd`, `3d1593e`, `e3ac36e` | codex/default/standard esc:T5(ceiling) |
| pk-2 | HIGH     | The libraries of a set that failed its checks are loaded anyway        | `[x]`  | `12fa2fa`, `9b12157` (and `1348782`) | codex/default/standard |
| pk-3 | MEDIUM   | A plain Arch build can put an older package, with the set in it, into dist/ | `[x]`  | `26910e5`, `07ebee4` | codex/default/standard |
| pk-4 | MEDIUM   | A package whose directories above the set cannot be entered still passes | `[x]`  | `2faadcf` | codex/default/standard |
| pk-5 | MEDIUM   | Licence copies of an Arch package may be links out of it, or unreadable, and pass | `[x]`  | `8876601` (and `547726c`) | codex/default/standard |
| pk-6 | MEDIUM   | A temporary directory with a space in its name fails a good package    | `[x]`  | `25fb666`, `a60f802`, `b26f6b6` (and `3e008bf`) | codex/default/standard esc:T5(ceiling) |

**Embedded player Slice 5 review, 2026-11-14 (closed 2026-11-14):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `0aeeff0..3d2fef6`: `findings`. Two candidates, two
admitted, none declined. Record:
`.agents/review/codereview-2026-11-14-embedded-controls.md`.

| ID   | Severity | Impact (one line)                                                      | Status | Commit | Reviewer |
|------|----------|------------------------------------------------------------------------|--------|--------|----------|
| pc-1 | MEDIUM   | A line that arrives in pieces is read past the limit of whoever waits for it | `[x]`  | `a909c20` | codex/default/standard |
| pc-2 | MEDIUM   | A play that ends in an error leaves Vela's window in fullscreen for 50 seconds | `[x]`  | `4118fea`, `c872dad`, `060a5fd`, `c681cd4` | codex/default/standard esc:T5(ceiling); the last repair: codex wrote it; reviewed by the agent |

**Embedded player Slice 4 review, 2026-11-13 (closed 2026-11-14, all three verified):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `74f44b6..e8db400`: `findings`. Three candidates, three
admitted, none declined. Record:
`.agents/review/codereview-2026-11-13-embedded-hdr.md`.

| ID   | Severity | Impact (one line)                                                      | Status | Commit | Reviewer |
|------|----------|------------------------------------------------------------------------|--------|--------|----------|
| hd-1 | MEDIUM   | An old description of the output can replace a newer one               | `[x]`  | `499a0d3` | codex/default/standard |
| hd-2 | MEDIUM   | A profile mpv applies by itself when a file loads can undo the HDR target | `[x]`  | `7639c0a` | codex/default/standard |
| hd-3 | MEDIUM   | The drawing thread waits for mpv each time it sets the HDR target      | `[x]`  | `0e7adca` | codex/default/standard |

**Embedded player Slice 3 review, 2026-11-13 (closed 2026-11-13):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `053cb36..0a63799` with `a02db80`: `findings`. Nine
candidates, nine admitted, none declined. Record:
`.agents/review/codereview-2026-11-13-embedded-core.md`.

| ID   | Severity | Impact (one line)                                                      | Status | Commit | Reviewer |
|------|----------|------------------------------------------------------------------------|--------|--------|----------|
| ec-1 | HIGH     | A window closed while a play is starting leaves that play a pointer to a surface that is gone | `[x]`  | `fffc3bd` | codex/default/standard |
| ec-2 | HIGH     | A start that times out lets go of a worker that is still running       | `[x]`  | `af4f142`, `d7d850a`, `7fa009b` | codex/default/standard esc:T5(ceiling) |
| ec-3 | MEDIUM   | The settings read at start-up waits forever on a settings path that is not a regular file | `[x]`  | `d804fc8`, `867a694`, `d66bb7b` | codex/default/standard esc:T5(ceiling) |
| ec-4 | MEDIUM   | An include inside a profile the user selects is applied after Vela's protected options | `[x]`  | `85b38ff`, `f80bf0c`, `1b7b6b4` | codex/default/standard esc:T5(ceiling) |
| ec-5 | MEDIUM   | Close can stop the play that replaced the one it was for               | `[x]`  | `2a04402` | codex/default/standard |
| ec-6 | MEDIUM   | An embedded start that fails after the checks passed fails the play instead of falling back | `[x]`  | `31eacad`, `ff147c2` | codex/default/standard esc:T5(ceiling) |
| ec-7 | MEDIUM   | A stream-auth file whose removal fails once is never removed           | `[x]`  | `9026b4f` | codex/default/standard |
| ec-8 | LOW      | A failed embedded start leaves the marker payload file behind          | `[x]`  | `e66a928` | codex/default/standard |
| ec-9 | LOW      | Every embedded play adds a registry the compositor keeps for the life of Vela | `[x]`  | `2f65c44`, `2e3ad7e` | codex/default/standard esc:T5(ceiling) |

**Embedded player Slice 2 review, 2026-11-13 (closed):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `1cedb48..90db1a6`: `findings`. Four candidates, four
admitted, none declined; all four fixed and verified by codex (sel-1
after two reopens, sel-4 after one). Record:
`.agents/review/codereview-2026-11-13-player-selection.md`.

| ID    | Severity | Impact (one line)                                                      | Status | Commit | Reviewer |
|-------|----------|------------------------------------------------------------------------|--------|--------|----------|
| sel-1 | MEDIUM   | A play that fails on an unreadable settings file leaves its session and transcode behind | `[x]`  | `88c631b`, `51652d9`, `320b023` | codex/default/standard esc:T5(ceiling) |
| sel-2 | LOW      | A quality step-down makes the fallback explanation appear a second time | `[x]`  | `12828ca` | codex/default/standard |
| sel-3 | LOW      | A play replaced within 1.5 s uses up the fallback explanation unseen    | `[x]`  | `50e57e4`, `db0b8b6` | codex/default/standard |
| sel-4 | LOW      | The test for play's refusal passes with the refusal removed             | `[x]`  | `47eec9a`, `29445f2` | codex/default/standard esc:T5(ceiling) |

**Embedded player Slice 1 review, 2026-11-13 (closed):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `b19d7d1..b719a65`, Slice 1 paths only: `findings`. Two
candidates, two admitted, none declined; both are about tests, neither
changes what the external player does. Record:
`.agents/review/codereview-2026-11-13-player-seam.md`.

| ID   | Severity | Impact (one line)                                                     | Status | Commit | Reviewer |
|------|----------|-----------------------------------------------------------------------|--------|--------|----------|
| ps-1 | MEDIUM   | The Rust suite fails at random: two tests delete each other's file     | `[x]`  | `4fbff87`, `1d7c405` | codex/default/standard |
| ps-2 | LOW      | A credential-in-arguments regression passes the JavaScript checks      | `[x]`  | `94d067e`, `bdecf65`, `b84baeb`, `2c50ae5`, `e1ff242`, `053cb36` | codex/default/standard esc:T5(ceiling); reopened four times on the guard; closed as it stands, 2026-11-14 (`ps-2.contested.md`, A) |

**Embedded player Slice 0b review, 2026-11-13 (closed):** codereview codex
(called plainly; the host's codex config resolves to gpt-6-astra @ max;
standard) over `5f1d9b6..b19d7d1`: `findings`. Three candidates, three
admitted, none declined; all three fixed and verified by codex (lm-2
after one reopen). Record:
`.agents/review/codereview-2026-11-13-libmpv-set.md`.

| ID   | Severity | Impact (one line)                                                     | Status | Commit | Reviewer |
|------|----------|-----------------------------------------------------------------------|--------|--------|----------|
| lm-1 | MEDIUM   | The CI decode check passes when a decoder produces nothing            | `[x]`  | `ec97d6e` | codex/default/standard |
| lm-2 | MEDIUM   | A set missing its licence texts passes the "every file" integrity check | `[x]` | `7ca7e75`, `9cb85ea` | codex/default/standard esc:T5(ceiling) |
| lm-3 | MEDIUM   | The pin test stays green when an unverified archive reaches the compiler | `[x]`  | `1e2b953`, `29026c2` | codex/default/standard |

**Embedded player PLAN review recorded 2026-11-12:** openreview codex
(gpt-6-astra @ max, grade not declared) over `c692305..cf35ddf`:
`acceptable_with_changes`. Three plan findings admitted (ep-1 HIGH, ep-2
HIGH, ep-3 MEDIUM); the owner adopted all three on 2026-11-12 and the
plan is revised; the revised text is not re-reviewed. Record:
`.agents/review/openreview-2026-11-12-embedded-player-plan.md`.

**macOS AirPlay PLAN review recorded 2026-08-20:** owner-directed
`openreview claude` used Claude Code 2.1.237 / `claude-opus-5` / `xhigh` over
`32ef827f..9a79bb3`. Two completed verdicts are retained: first
`acceptable_with_changes` with a capability-proof permission failure, second
schema-valid `acceptable_with_changes` with `capability_ok:true`. Seven
consolidated plan findings are admitted; no recommendation is adopted. Full
provenance, verdicts, intake, and contested choices:
`.agents/review/openreview-2026-08-20-airplay-plan.md`.

Workflow: unprimed whole-change judgment uses
`.agents/playbooks/openreview.md`; finding-specific fix verification uses
`.agents/playbooks/codereview.md`. Reviews of this repo go to `codex`, called
plainly with no model or effort override; Claude is not an eligible default
reviewer here. Historical or explicitly owner-directed Claude, Agy, and Grok
loops retain their recorded provenance but are not precedent for current
reviewer selection.
Per-finding detail: see `.agents/review/findings/<id>.md`.
Closed prior loops: `.agents/review/2026-07-04-feature-batch-closed.md`
(rev-1..rev-6) and `.agents/review/2026-07-04-smb-native-closed.md`
(smb-1..smb-6).

**`openreview codex` 2026-07-26 over `72e0f48..a8a9fec`: 7 FINDINGS, ALL
FIXED through 1.0.54.** The original `or-1` HIGH and `or-2`..`or-7` MEDIUM
findings are closed. Two follow-up rounds found two further HIGH defects, also
fixed: the current quality was reconstructed incorrectly across a second
step-down, and the live scenario discarded its required source id while the
harness selected the wrong Plex connection. Full verdict and triage:
`.agents/review/openreview-2026-07-26.md`.

**`tr-11` PLAN review recorded 2026-07-26:** an owner-directed one-off
`openreview claude` used Claude Code 2.1.220 defaults, with no model or effort
override, and resolved `claude-opus-5[1m]`. The exact range
`dbdbbdd78c1dd23fca0d53ef6274be40d5620e6a..2c85864d03fe743ed126830c414721a03af76459`
returned five schema-valid findings with matching pins and
`capability_ok:true`. Revision 2 corrects the provider contract, adds the
decision-session live assertion, scopes the `Web` evidence, and preserves the
header negative canonically. The broader observability and query-duplication
risks are admitted separately as `tr-12` and `tr-13`. This explicit one-off
does not alter the repo's default reviewer routing. Full provenance and triage:
`.agents/review/findings/tr-11.md`.

**`tr-11` VERIFIED / CLOSED 2026-07-26** — both Plex universal-transcode
builders now select `X-Plex-Client-Profile-Name=Web` at 1.0.55 (`f185449`);
`5c27f89` parses the real start URL and requires exactly one pair. Full local
verification, independent missing/duplicate/wrong-value mutations, clean Linux
38/38, and real-Plex live-transcode 1/1 pass. Plain Codex CLI 0.145.0 resolved
`gpt-5.6-sol` at max by default and accepted exact
`78ace3dde59c6ee998a4525ec55520d6e49c6902..5c27f892cb2ca268e56a66d122c3c4cdf21bd7a2`
with `capability_ok:true`, `guard_confirmed:true`, no comments. Detail:
`.agents/review/findings/tr-11.md`.

**`tr-10` VERIFIED / CLOSED (HIGH, raised and closed 2026-07-26)** — 1.0.56
removes the Plex token from the universal-transcode URL and returns the same
private token header for direct and transcoded delivery. Implementation
`d91e8d2` plus Claude review correction `ca15258` passed independent guard
mutations, the full local gate, clean Linux E2E 38/38, real-Plex
`live-transcode` 1/1, and a fresh Claude re-review PASS. Detail:
`.agents/review/findings/tr-10.md`.

**`tr-12` VERIFIED / CLOSED (MEDIUM, 2026-07-26)** — 1.0.57 distinguishes
credential-safe Plex decision failures from valid refusals: the quality menu
uses its inline alert, while explicit tiers log once and retain Original.
Implementation `9cde6b2` passed every independent mutation, the complete local
gate, Linux E2E 39/39, and real-Plex `live-transcode` 1/1. Owner-directed Claude
Code 2.1.220 resolved `claude-opus-5[1m]` with no model or effort override and
accepted exact `a7d792e..9cde6b2` with `capability_ok:true`,
`guard_confirmed:true`, and no comments. Detail:
`.agents/review/findings/tr-12.md`.

**`tr-13` VERIFIED / CLOSED 2026-07-27 (LOW, raised by the `tr-11` plan
review)** — the shared universal-transcode query contract landed in 1.0.58 at
`81d5497`; the local gate, six independent mutations, relevant Linux
`plexdecision`, and real-Plex `live-transcode` passed. The owner ruled the
unrelated Linux harness races non-blocking for this LOW refactor. Kimi Code CLI
0.29.2 / `kimi-code/k3` / `max` / standard accepted exact
`735b591..81d5497` with `capability_ok:true`, `guard_confirmed:true`, and no
comments. Its decision-only missing-`copyts` mutation made the focused Rust
guard fail 1/1 for the intended query mismatch; exact restoration passed 1/1,
and the disposable worktree was clean and removed. The earlier Claude missing
payload and Grok HTTP 401 remain recorded transport failures and contributed no
verdict.
Plan: `.agents/plans/tr-13-plex-universal-query-builder.md`.
Detail: `.agents/review/findings/tr-13.md`.

Transcoding slice-3 loop `tr-3..tr-9` CLOSED 2026-07-25: all seven findings from
the `codereview codex` pass over `b94fcd1..e0e5fc7` are admitted and fixed —
tr-3/tr-5/tr-7 at `049ed78`, then tr-4 `d24224b`, tr-6 `996c417`, tr-8 `47255a8`,
tr-9 `a53da15`, with slice 4's UI at `f236d38`. Thirty regressions were injected
separately and each failed for its own reason; two guards written during those
passes were found VACUOUS, strengthened, and re-proven (`512d67f`, `696ec7e`).
Fixing tr-6 uncovered a separate pre-existing defect — reqwest's error `Display`
embeds the full URL, so the teardown's failure log printed exactly what its own
comment forbade — fixed and guarded in the same commit. **That was first
recorded as leaking the Plex token; it did not.** Both teardowns authenticate by
header, so the exposure was the server address and session handle. A sweep for
the same class across every HTTP path found nothing further: every request Vela
makes is header-authenticated. Correction and sweep in the finding file. **No
external review has run on any of these fixes, and none of it has been exercised
against a real server.** Detail: `.agents/review/findings/tr-3.md`.

Playback-source-policy PLAN review CLOSED 2026-07-19: `openreview claude`
(`claude-fable-5` @ max, competitive) over exact range
`ad27cf01ac9183ee8d2f5d713ea5fb535a895b93..13405dc16dca4c48808ace805674f0013161b53e`:
no material issue. The schema-valid one-shot verdict was clean with the exact
pins and an empty findings array. The owner's conditional approval therefore
authorizes implementation of `.agents/plans/playback-source-policy.md`.

Config-integrity/recovery PLAN review CLOSED BY OWNER 2026-07-23:
`openreview claude`
(Claude Code 2.1.218 / `claude-opus-4-8` @ max, owner-selected inline
competitive review) over exact range
`7a4b5b02cb7287559944cab7246d2a4dd0c5c5d2..bf3730a14105465f6f5a7edd6e3fd326acd57132`
returned one schema-valid MEDIUM finding. `cir-1` is ADMITTED: an invalid
combined pre-split config reaches copy that promises connections are already
separate, then settings recovery replaces the only live token copy. Revision 4
resolves it by renaming the complete invalid combined file, extracting no
connection data, and disclosing required reconnection. The owner declined a
follow-up external review and explicitly activated implementation; no clean
follow-up verdict is claimed. Detail: `.agents/review/findings/cir-1.md`.

Finding `mpx-1` VERIFIED 2026-07-19: the independent multi-Plex source model,
legacy migration, repeatable identity-pinned linking, exact-row removal, and
two-machine collapse/override proof were accepted in substantive round 1 by
Claude Code 2.1.215 / `claude-fable-5` / xhigh / standard at exact head
`c32a59b` against base `34ad47c`, with `guard_confirmed:true` and no comments.
Claude independently broke exact-row removal, observed the focused Rust guard
fail, restored it green, and left the detached worktree clean. The two earlier
MCP transport failures did not count as rounds. The separately approved but
unimplemented Settings default-playback preference remains disclosed and
open; after the accepted review, the owner explicitly directed the core to
merge with that control deferred as a follow-up. Branch:
`fix/mpx-1-multi-plex` (landed on `main`). Detail:
`.agents/review/findings/mpx-1.md`.

Finding `chr-1` VERIFIED 2026-07-19: after clean EOF, the
authoritative Home refresh used to precede the owning server's played-state
response, so a newly eligible next episode could remain absent until manual
Refresh. Implementation `6ec2ba6` moves that one refresh after the settled
attempt without delaying sequence release or adding reloads. Five production
regressions were separately proven red/restored-green; all local gates and the
fresh-build Linux real-app suite 29/29 pass. Accepted with no material issues
by an in-session Claude Code 2.1.215 review at head `5a7cabf`, owner-directed
after the headless MCP transport failure (same-vendor caveat recorded).
Branch: `fix/chr-1-post-mark-refresh`. Detail:
`.agents/review/findings/chr-1.md`.

Finding `pws-1` VERIFIED 2026-07-18: automatic playlist and
Continue Playing successors now inherit the completed mpv process's actual
fullscreen and maximized state under exact-session authority, while manual
plays retain configured defaults. Eight production regressions have separate
red/restored-green proof; final local verification and the exact-source Linux
real-app suite 28/28 pass. Claude Code 2.1.214 / `claude-opus-4-8` / high /
standard accepted exact head `8d4c7bc` against base `f40da74` with
`guard_confirmed:true`, after independently breaking and restoring the stale-
session guard. No comments remained. Branch:
`fix/pws-1-playback-window-state`. Detail:
`.agents/review/findings/pws-1.md`.

Finding `wsp-1` VERIFIED 2026-07-18: a successful manual watched-state
edit used to blank a paginated browse grid, reload only page one, and lose the
owner's scroll position. The implemented fix buffers a fresh authoritative
listing through the prior depth, publishes once under exact
root/generation ownership, and restores scroll without weakening merged
watch-state truth. Seven behavior families have separate production-mutation
red/restored-green proof, local gates pass, and the exact-source Linux suite
passed 28/28. After the owner authorized a one-finding transport fallback,
Claude Code 2.1.214 / Opus 4.8 / high accepted exact head `32b0777` against base
`dd67c06` with `guard_confirmed:true`. Claude independently restored the old
grid-tearing refresh, observed the focused guard fail for the intended reason,
restored exact head, and observed 5/5 green with an empty status and diff. No
material defect was found. Branch: `fix/wsp-1-preserve-watch-edit-position`.
Detail:
`.agents/review/findings/wsp-1.md`.

Loop `oled-1` CLOSED 2026-07-17 at Vela 0.1.57 (`6029dbf`): OLED Black
supplies a literal `#000000` canvas, removes the ambient gradient/grain, and
dims chrome through semantic tokens without adding any media opacity or filter.
Picker and first-paint catalogs are synchronized. Five source regressions and
one real-app media-opacity regression was separately proven red and restored
green; local frontend/Rust gates and the focused fresh-binary Linux scenario
pass. The OLED Home screenshot was inspected. Claude Fable 5 accepted exact head
`6e0144d` against base `d1fd8ee` with an independent production-mutation proof,
`guard_confirmed:true`, and no material finding. The exact implementation and
version surfaces were checksum-matched on Linux; a fresh `vela v0.1.57` binary
built and the complete real-app suite passed 27/27. Detail:
`.agents/review/findings/oled-1.md`.

Loop `ui-s3` CLOSED 2026-07-17 at Vela 0.1.56 (`d3f3636`): the approved motion
and designed-empty-state slice is implemented through exact production head
`841f749`. Every focused
behavior was separately mutation-proven; three initially vacuous source guards
were repaired and re-proven, reduced-motion duration and transition regressions
failed in the real app, and the existing image-polish geometry guard caught the
detail entrance's transient document scrollbar before viewport containment
restored it. Canonical frontend verification, fresh normal/reduced focused runs,
and the complete fresh-binary Linux real-app suite 27/27 pass. Primary Claude
Code 2.1.212 / Fable 5 accepted exact head `6075f52` against base `c28dbd2` with
an independently executed production-mutation proof, `guard_confirmed:true`,
and no material finding. The owner removed Agy and the default secondary-review
gate on 2026-07-17. Final local cross-language verification and a fresh
`vela v0.1.56` Linux real-app suite 27/27 pass. Slice 3 is complete. Detail:
`.agents/review/findings/ui-s3.md`.

Loop `ui-s2` CLOSED 2026-07-16 at Vela 0.1.55 (`49c0dc9`): media images now use
a source-aware 180ms opacity reveal over fixed fallbacks; the functional Plex
QR remains the sole no-fade exception. All focused guard families were
independently red-proven by the coder; canonical frontend verification and
focused normal/reduced Linux runs pass, and the complete real-app suite passed
26/26. Primary Claude Fable 5 accepted exact head `0ccb269` against base
`e98220e` with
`guard_confirmed:true` and no material comments. Grok's failed attempts remain
discarded; on the owner's instruction, Agy 1.1.3 / Gemini 3.1 Pro (High)
replaced it and independently accepted the same exact range with
`guard_confirmed:true`, executed red/restored-green evidence, and no material
comments. Slice 2 is complete. Detail:
`.agents/review/findings/ui-s2.md`.

Loop `car-1` CLOSED 2026-07-16: remove the duplicate Play/Resume action row
beneath Continue Watching while preserving the centered card and its context
menu. Implementation `507fb2f`; exact guard red/restored-green, affected Linux
scenarios 4/4, full Linux E2E 25/25, and a separately red-proven reviewable
source guard through `a1b839b`. Primary Claude Fable 5 accepted exact reviewed
head `7c9046b` with `guard_confirmed:true` after breaking/restoring all three
source-guard legs; independent Grok 4.5 accepted the same exact range with its
own duplicate-row guard proof. Both returned no material finding. Final version
0.1.54: `c8aa15e`. Detail: `.agents/review/findings/car-1.md`.

Loop `ui-s1` CLOSED 2026-07-16: theme-correct visual-language foundation is
implemented through `c1c4db4` and versioned as 0.1.53 at `0ce3629`. Primary
Claude Fable 5 and independent Grok 4.5 both accepted exact reviewed head
`969f06a` against base `d96eb46` with `guard_confirmed:true`, after separately
breaking and restoring the focused primitive/icon/theme guards. Both returned
no material comments. Detail: `.agents/review/findings/ui-s1.md`.

Finding `ceof-2` OPEN 2026-07-16: Claude Fable 5 plan `openreview` found that
clean-EOF dispatch holds the app-wide watch-edit lock across potentially long
offline playlist advancement. The finding is ADMITTED at LOW severity; no code
change is authorized until the owner chooses a revised plan. Detail:
`.agents/review/findings/ceof-2.md`.

Loop `ceof-1` CLOSED 2026-07-16: **primary Claude code review accepted with
`guard_confirmed:true`** over exact base `07ecb467` and reviewed head
`d6bcb12`. Claude independently broke/restored both the newer-session and
tombstone guard families and passed all 140 Rust tests. Two prior accepted Grok
guard proofs remain independent secondary review. Detail:
`.agents/review/findings/ceof-1.md`.

Loop `pl-s5` CLOSED 2026-07-16: **accepted clean by two independent external
reviewer sessions at r1** (Grok 0.2.101 / `grok-4.5`, each
`guard_confirmed:true`; base `21ae7a0`, reviewed head `9d6716c`). Slice 5 adds
three-mode Continue Playing, exact-session clean-EOF arbitration, cross-season
episode walking, literal rendered-list ordering, no-repeat behavior, and both
Vela/server playlist terminal handoff. Both reviewers independently produced
focused red/restored-green proofs and returned no material comments. Restored
verification passed 132 Rust tests, zero npm/RustSec vulnerabilities, and the
fresh-build Linux real-app suite 24/24. Detail:
`.agents/review/findings/pl-s5.md`.

Loop `pl-s4` CLOSED 2026-07-16: **accepted clean by two independent external
reviewer sessions at r1, including the full-suite integration repair** (Grok
0.2.101 / `grok-4.5`, each `guard_confirmed:true`). Implementation base
`97acab1`, head `963ef73`; integration-guard base `963ef73`, head `4090d73`.
Slice 4 adds read-only Plex/Jellyfin/experimental-Emby server playlists,
per-source availability, and exact-session fresh-read sequence playback with
no server or local playlist writes. The coder red-proved every claimed source,
UI, sequence, and write boundary; restored verification passed 123 Rust tests
and Linux real-app E2E 21/21. Four independent reviewer proofs across the two
exact ranges returned no comments. Detail:
`.agents/review/findings/pl-s4.md`.

Loop `pl-s3` CLOSED 2026-07-15: **accepted clean by two independent external
reviewer sessions at r1** (Grok 0.2.101 / `grok-4.5`, each
`guard_confirmed:true`; base `cdfc91a`, reviewed head `304f493`). Slice 3 adds
durable cross-source Vela playlists, retained unavailable entries, owned UI
status, and exact-session, fresh-read sequence advancement. The coder
separately red-proved the storage, CRUD, session, UI, and playback-sequence
behaviors; restored verification passed 118 Rust tests and Linux real-app E2E
20/20. Both reviewers independently produced exact focused red/green proofs
and returned no comments. Detail: `.agents/review/findings/pl-s3.md`.

Loop `pl-s2` CLOSED 2026-07-15: **accepted clean by two independent external
reviewer sessions at r1** (Grok 0.2.101 / `grok-4.5`, each
`guard_confirmed:true`; base `4e4eec0`, reviewed head `c6bc5c1`). Slice 2 makes
the shared backend path the sole successful-play recent writer, preserves
failed-launch curation, and orders start recording before the matching end
stamp. The coder separately red-proved every claimed behavior; the reviewers
independently proved the failed-launch side-effect and start/end-boundary
guards and returned no comments. Detail: `.agents/review/findings/pl-s2.md`.

Loop `pl-s1` CLOSED 2026-07-15: **accepted clean by two independent external
reviewer sessions at r1** (Grok 0.2.101 / `grok-4.5`, each
`guard_confirmed:true`; base `7f8a2c2`, reviewed head `ec5d613`). Slice 1
deletes the ephemeral queue and adds explicit Play / Resume / Play from
Beginning behavior across playback surfaces while retaining neutral EOF
plumbing for durable playlists. The coder red-proved seven distinct production
regressions and restored Linux E2E 18/18; both reviewers independently
red/green-proved the forced-beginning backend guard and returned no comments.
One Claude Fable 5 attempt plus its allowed retry failed closed and do not count.
Detail: `.agents/review/findings/pl-s1.md`.

Loop `dlr-s8-final` CLOSED 2026-07-15: **accepted clean at r1** (Claude Code
2.1.210, `claude-fable-5`, `guard_confirmed:true`; base `33163c5`, reviewed
head `ebcd81a`). Scope was the complete Slice 8 integration/version range:
exact Node/npm enforcement, matching WebKit driver fixture, 0.1.51 surfaces,
live Jellyfin readiness, fresh package collection, and durable verification
evidence. Claude independently red-proved the Node pin, restored it green,
ran the artifact guard, verified every version surface, left a clean worktree,
and returned no comments. The dependency-refresh plan is complete. Detail:
`.agents/plans/dependency-lts-refresh.md`.

Loop `dlr-s8-4` CLOSED 2026-07-15: **accepted clean at r1** (Claude Code
2.1.210, `claude-fable-5`, `guard_confirmed:true`; base `58279a0`, reviewed
head `f7bc344`). The final 0.1.51 Linux package run exposed stale 0.1.39 and
0.1.50 artifacts being recopied into `dist/`. `bff2905` validates exact Linux
bundle selections, clears only selected generated targets, and adds a
canonical hermetic regression. Author and reviewer independently reproduced
the five-file red result and restored the two-file green result; the real
0.1.51 deb/rpm build also passed. Claude returned no comments. Detail:
`.agents/review/findings/dlr-s8-4.md`.

Loop `dlr-s8-3` CLOSED 2026-07-15: **accepted clean at r1** (Claude Code
2.1.210, `claude-fable-5`, `guard_confirmed:true`; base `39b233a`, reviewed
head `32b8e83`). The matching WebKit driver exposed a live Jellyfin harness
race where static Home satisfied the library-ready wait before an actual
server library rendered. The fix and deterministic guard landed at `5532e93`
and `8366b4f`; author and reviewer independently proved the old predicate red,
the restored guard green, and the complete live Jellyfin scenario passed at
0.1.51. Claude returned no comments. Detail:
`.agents/review/findings/dlr-s8-3.md`.

Loop `dlr-s8-2` CLOSED 2026-07-15: **accepted clean at r1** (Grok 0.2.101,
`guard_confirmed:true`; base `76c844c`, reviewed head `f3e5601`). The Slice 8
audit found an official Ubuntu WebKitWebDriver 2.52.3 package exactly matching
the VM's WebKitGTK, superseding the skewed Debian 2.50.6/ICU72 fixture.
`ec7c43e` pins both architecture packages, stamps cache identity, and removes
the old ICU shim. Author and reviewer checksum/cache guards passed, the ARM64
session/IPC/UI probe and full E2E 18/18 passed, and Grok returned no comments.
Detail: `.agents/review/findings/dlr-s8-2.md`.

Loop `dlr-s8-1` CLOSED 2026-07-15: **accepted clean at r1** (Grok 0.2.101,
`guard_confirmed:true`; base `33163c5`, reviewed head `0934628`). The Slice 8
integration audit found that local Bash and PowerShell package scripts could
install/build without the pinned Node/npm pair. `4cba5db` adds one assertion
derived from `.node-version` plus `packageManager` and reuses it in local,
CI, and release paths. The author and Grok independently proved both npm and
Node mismatch legs red, restored green, and Grok returned no comments. Detail:
`.agents/review/findings/dlr-s8-1.md`.

Loop `dlr-s7` CLOSED 2026-07-15: **accepted clean at r1** (Grok 0.2.101,
`guard_confirmed:true`; base `8a563c9`, code head `1d619fd`). Scope was
dependency-refresh Slice 7: reqwest 0.13.4 with explicit query support and
native TLS without ALPN, plus the duplicate-family lock consolidation. Grok
independently removed only `query`, observed compiler failures at Vela's real
query call sites, restored the disposable worktree to a clean locked build,
and returned no comments. Full local, Linux E2E/live-server, and native package
verification is recorded in `.agents/plans/dependency-lts-refresh.md`.

Loop `dlr-s6` CLOSED 2026-07-15: **accepted clean by both external reviewers
at r1** (Grok 0.2.101 and Claude Code 2.1.210 / `claude-fable-5`, each
`guard_confirmed:true`; base `c8b9159`, code head `3a002fa`). Scope was
dependency-refresh Slice 6: serde XML 0.8 Plex mappings, strengthened fixtures,
live Plex browse/detail/episode/play/watch/scan coverage, and handled signal
cleanup. Each reviewer independently injected an optional attribute regression,
observed the exact targeted failure, restored its disposable worktree green,
and returned no comments. Full verification and the harness-only first-live-run
correction are recorded in `.agents/plans/dependency-lts-refresh.md`.

Loop `eet-1` CLOSED 2026-07-15: **accepted clean at r1** (Grok 0.2.101,
`guard_confirmed:true`; base `26a48ca`, code head `01e30cf`). The
owner-approved slice adds attempt-owned eight-second edit-error expiry and
deterministic exact-timer / stale-callback guards. Four coder regressions and
Grok's independent ownership regression were proven red; targeted, full Linux,
and both live-server paths are green. The owner subsequently confirmed the
exact stopped-Plex timing path on installed 0.1.50. Detail:
`.agents/review/findings/eet-1.md`.

Loop `fwer-1` CLOSED 2026-07-15: **accepted clean at r1** (Grok 0.2.101,
`guard_confirmed:true`; base `012a031`, code head `b5c170a`). Scope was the
failed-watch-edit recovery follow-up: failed browse/search/person/drill/detail
edits keep exact loaded identity and make no listing request; Home alone heals
its transient curation after backend rollback. Grok independently proved the
old broad recovery and a same-cardinality substitution red, then restored the
head and passed `pagefail`. Coder verification: four distinct red proofs,
local checks/build/Rust gates clean, Linux E2E 18/18, and the exact opt-in live
Plex outage/restart path passed. Detail: `.agents/review/findings/fwer-1.md`.

Loop `lrs-code` OPEN (library-refresh-scan IMPLEMENTATION review; batch
adaptation, no per-finding branches). Base `63560a6` (plan APPROVED), head
`ca84f5b`. **r1 reopened 4, all fixed (`e9edac8`); r2 (codex-cli 0.144.1,
2026-07-13) reopened 8 MEDIUM — 7 admitted, 1 split (half admitted, half
declined).** One behavior defect (lrs-1: the empty-Home redirect's
`navEpoch` bump suppresses the refresh error aggregate); the other seven are
vacuous-guard findings against the plan's own required tests. Full trail and
the DECLINED reason: the plan's `## Code review log`
(`.agents/plans/library-refresh-scan.md`) — not restated here. Fixes land one
per commit, guard-proven on the Linux VM; r3 re-reviews. E2E suite 16/16 at
`ca84f5b` (VM); local CI green.

Item-detail-view PLAN-review loop CLOSED 2026-07-06: **accepted at r3** (base=head
`410fa4e`; three codex rounds, six findings idv-1..6 — full trail in the plan's
`.agents/plans/item-detail-view.md` `## Review log`, not restated here). A healthy
converging loop (r1 found 4, r2 found 3 incl. one correcting an r1 error, r3 clean).
Plan APPROVED for implementation; slices land 1-5, each its own commit + reviewloop.

Loop idv-s1 CLOSED 2026-07-06: **accepted clean, no findings** (codex read-only,
`guard_confirmed:false` — coder guard-proved red/green). Scope was **item-detail-view
slice 1** (base `fd0c414`, head `a2abcb7`): backend-only `DetailDto` + `item_detail`
trait method (graceful default) + `get_item_detail` command + Plex `PlexDetail` serde
parse over `/library/metadata/{rk}` + `to_detail` mapper (cast headshots via the
tokened poster path — accepted exposure class). Nav unwired (flip is slice 5). cargo
test 133 green, clippy -D warnings clean. Same no-branches adaptation. REMAINING for
the feature: slices 2 (JF/Emby), 3 (local), 4 (info components), 5 (nav flip).
(Superseded 2026-07-08 by the owner amendment — see the idv-s2 loop below.)

Loop br CLOSED 2026-07-10 (owner-invoked `playbook reviewloop codex`):
batch pass over the unpushed range `a39be7f..2f33185` (19 commits) returned
3 candidates, **3 admitted, 0 declined, all three fixed and accepted**
(br-1 `8c596d0`, br-2 `36dec5d`, br-3 `88ab605` — docs in
`.agents/review/findings/`). All review-hardening/tooling, no app defects
in the batch: resume's recents-fallback guard restored via the mock's new
`minResumeTicks` (red/vacuous-pass/green proven on the Linux VM — the
severed backend fallback fails the new shape at "0.125s vs 7500ms" while
the old shape passed over the same broken build); the mock search branch
now enforces the client query contract (eh-12 class; Series-narrowing red
proven); bump.sh keeps package-lock's root versions in sync (scratch-
worktree proven). Final full suite 10/10 at the committed state. No
version bump: tests/mock/tooling only, shipped binary unchanged.

Loop idv-s6 CLOSED 2026-07-09: **accepted at r2** (codex read-only,
`guard_confirmed:true` both rounds). Scope was the **owner-playtest polish
round: hero episode Info routing** (base `c2ab703`, head `18c5bcd`;
`d7b938f` fix + `4552a66` bump 0.1.41 + `18c5bcd` r1 fix). Owner-reported
on 0.1.40: context-menu Info on a hero (Continue Watching) series episode
opened the degraded single-episode page, not the season page. Root cause:
the hero's recents copy wins the hero dedup, and a snapshot recorded
before ItemDto carried parent keys (pre-0.1.35) never heals — re-plays
from the hero re-record the same key-less copy — so `seasonKeyFor()` had
nothing to route with. Fix in layers the snapshot's vintage can't defeat:
`DetailDto` + the `PlexDetail` parse now carry namespaced
`parentRatingKey`/`grandparentRatingKey` (guard:
`to_detail_maps_and_namespaces` asserts them — proven red/green by nulling
the `to_detail` mapping), and `openInfo`'s episode branch opens the
degraded view immediately then UPGRADES `detailView` to the season page
when the detail fetch resolves a parent key (deferred JF/Emby backends
keep the degraded page via the graceful `Err`). **r1 reopened 1 MEDIUM,
admitted — and it was load-bearing: the liveness guard compared the raw
pre-assignment object against the deep-`$state` PROXY (always false; the
upgrade would never have run).** Fixed `18c5bcd`: capture
`opened = detailView` AFTER assignment and compare proxy identity. r2
accepted clean. Verified: cargo test 67, clippy `-D warnings`,
svelte-check 0/0, build clean; e2e 10/10 on the Linux VM with `d7b938f`
applied (the VM was powered off before `18c5bcd` — frontend-only change,
and the suite has no episode coverage anyway). NO automated frontend guard
for the hero flow (recorded gap) — the owner playtest on 0.1.41 is the
behavioral check.

Loop dls-s2 CLOSED 2026-07-09: **accepted clean at r1, no findings** (codex
read-only, `guard_confirmed:false` — the Linux-only suite can't run from the
mac host; the coder's red/green run is the recorded proof). Scope was
**drop-local-sources slice 2 — the E2E re-home to mock servers** (base
`ea3c410`, head `b41703a`; commits `80dd8e6` app fix + `b223951` suite +
`b41703a` bump 0.1.40): `mockjf.mjs` generalized (multiple movies,
`searchTerm` branch, per-item PlaybackInfo/PlayedItems/streams; the eh-12
query contract and eh-13 Range semantics kept), every scenario mock-served
and nav-flip-aware (card → info page → Play; ctx-menu play for
queue/curation; hero click for resume), mergedview + sourcedeadend rebuilt
as TWO-mock-server scenarios (server↔server dedup/override; hub-kept vs
empty-home-auto-open legs), markwatched on the `.watchedbadge` markup,
smoke's Settings tabs updated, `connectedtab` deleted with its SMB subject
(sspf-12 zombie-share coverage recorded LOST), `fetch-driver.sh` arch-aware
(arm64 debs pinned — the validation host is aarch64). The re-home
immediately banked a REAL app bug, the class this harness exists to catch:
the context-menu Play entry threw at click time (`mi` is a Svelte 5
`{@const}` lazy read over `menu.item`; the inline handler ran `closeMenu()`
first) — no play, no visible error; broken since the nav flip made the menu
the grid's play affordance, unreachable by the old click-to-play suite. Fix
`80dd8e6` (`playFromCtx` takes the item before closing, like every sibling
entry). Guard-proven red/green on the real app: pre-fix full run 8/10 with
EXACTLY the two ctx-menu-play scenarios red; post-fix 10/10; final 10/10 at
the committed head on the owner's Linux VM (Ubuntu 25.10 aarch64, Xvfb).
svelte-check 0/0, npm build clean, post-bump `cargo check --locked` clean.
**drop-local-sources is COMPLETE — all three slices landed.**

Loop dls-s3 CLOSED 2026-07-09: **accepted at r5** (codex read-only; rounds
r1-r4 reopened with 6/4/5/4 comments, ALL admitted and fixed — fix commits
`70a7a6a`+`02a918b`, `a76175c`, `95f340e`, `ec6a4b9` on slice head
`861442f`; r5 clean, `guard_confirmed:true`). Scope was **drop-local-sources
slice 3 — the docs/guidance sweep** (base `96c5836`, head `ec6a4b9`;
docs-only except one test hardening): README/ISSUES/repo-guidance
de-localed (legacy-config preservation note added), six obsolete plans
bannered CLOSED (smb-native-client, smb-share-root-autoadd,
smb-source-labeling, ssh-macos-guidance, local-metadata-revalidation,
smb-ssh-playtest-fixes), library-all-view-rework bannered PARTIALLY
OBSOLETE (merged-view machinery survives server↔server), e2e-harness
bannered RE-HOMED, and decision-log Status closures/amendments (2026-05-23
×3, 2026-06-10 canonical set, 2026-07-04 ×4, 2026-07-08 ×2). The one code
change: the config round-trip guard now asserts legacy SMB
username/password survive save — guard-proven red/green (a
`skip_serializing` on password fails exactly the new assertion), making
repo-guidance's "credentials included … guarded" claim true. The r3/r4
widening was the plan's non-exhaustive slice-3 file list, not churn — the
same dead-local drift class in docs the plan didn't name. Verified: cargo
test 67 + clippy `-D warnings` clean on BOTH the mac host and the Linux VM;
svelte-check 0/0 + npm build clean (VM). No version bump (test-only Rust
change, shipped binary identical; the bump folds into slice 2's landing).
Note: `a76175c` also carries the slice-2 `connectedtab.mjs` deletion
(staged early by mistake; acknowledged in-loop). REMAINING for DLS:
slice 2 (E2E re-home) — code written, awaiting Linux-VM validation.

Loop pb-s2 CLOSED 2026-07-09: **accepted clean at r1, no findings** (codex
read-only, `guard_confirmed:false` — no JS runner; owner playtest is the
plan-recorded behavioral check). Scope was **person-browse slice 2 — the
frontend** (base `1fef0e8`, head `b290b31`; 3 files +157/−24): cast cards and
director/writer names become buttons when `personKey` is present (plain text
otherwise — non-Plex sparse pages inert); clicking runs the new `personView`
browse root ("With <Name>" / "Directed by <Name>" / "Written by <Name>"
crumb, one-shot `get_person_items`, newest first, normal `open()` routing on
results). The plan-review bindings verified in-code by codex: root switches
clear `personView`, child drills preserve it (searchTerm pattern),
`refreshWatchState` re-runs the person query only at the root level, `goCrumb`
routes person roots to the re-run. svelte-check caught two defects pre-commit
(missing `onPerson` destructure; `svelte:element` a11y) — fixed before the
reviewed commit. Verified: svelte-check 0/0, npm build clean; bump 0.1.39
`8204a77`. **The person-browse feature is CODE-COMPLETE; REMAINING: owner
playtest** (incl. the plan's refresh case: mark-watched from the person grid
must keep the grid populated), then the env-gated live-filter check note in
the plan stands satisfied by the playtest itself (the grid IS the live check).

Loop pb-s1 CLOSED 2026-07-09: **accepted clean at r1, no findings** (codex
read-only, `guard_confirmed:false` — coder ran the red/green proof). Scope was
**person-browse slice 1** (base `02cbf39`, head `35fcc67`; 8 files +232/−15;
plan `.agents/plans/person-browse.md`, owner go 2026-07-09): Plex tag-id
capture on Role/Director/Writer (string-typed, digits-validated at mapping so
malformed ids degrade to plain text), `CastMember.person_key` +
directors/writers → `PersonRef`, `MediaSource::person_items` graceful default
+ Plex impl (section enumeration with rediscover-once, explicit-type
person-filtered listing with full Container paging, newest-first sort),
`get_person_items` command + registration, frontend type/render
compile-through (no visible change — clicks land in slice 2). Guards proven
red/green: to_detail person-key namespacing (nulled mapping fails it), serde
id capture, pure `person_filter_query` (asserts no token in the query).
Verified: cargo test 67, clippy 4-warning baseline, svelte-check 0/0, build
clean; bump 0.1.38 `62fd927`. REMAINING: slice 2 (clickable credits + the
person browse view).

Loop idv-s5 CLOSED 2026-07-08: **accepted clean at r1, no findings** (codex
read-only, `guard_confirmed:false` — no JS unit runner). Scope was the
**owner-playtest polish round: detail-page breadcrumb consistency** (base
`2b7e769`, head `496218e`; frontend-only, 3 files +30/−44). Owner-reported on
0.1.35: once a season page opened, the trail collapsed to Back + show link —
no direct way back to TV Shows. The change: the detail branch renders the
standard `.crumbs` bar (Back closes the detail; each underlying browse crumb
clickable — closes the detail then `goCrumb(i)`; the detail page itself is
the non-clickable current crumb via `detailCrumbTitle`); over Home the bar is
just Back. ItemDetail/SeasonDetail drop their private Back buttons, `onBack`
prop, and dead CSS; the season heading keeps its show/season links (still the
only route to the show from rail/search entries). Verified on the Windows dev
host: svelte-check 0/0 (would flag unused CSS), npm build clean; post-bump
`cargo check --locked` clean (0.1.36, `89d5391`). NO automated frontend guard
(recorded gap) — owner re-playtest is the check. REMAINING: owner playtest
0.1.36, then further Plex polish.

Loop idv-s4 CLOSED 2026-07-08: **accepted at r2** (codex read-only,
`guard_confirmed:false` both rounds — coder ran the red/green proof). Scope
was the **owner-playtest polish round: episode info navigation** (base
`4c56aac`, head `cc9f060`; slice `f1e36d3` + r1 fix `cc9f060`). Owner-reported
in the 0.1.34 playtest ("otherwise, successful test"): a home-rail episode
click opened a single-episode page with no season/show context. The change:
`ItemDto` gains source-namespaced `parentRatingKey`/`grandparentRatingKey`
(Plex: both listing parsers + season Directory rows; JF/Emby: SeasonId/
SeriesId; serde default/skip-none so recents + cache round-trip), frontend
`seasonKeyFor` prefers the episode's own parent key — so an episode clicked
from a rail/search opens the shared season page with the episode selected —
and the season page heading gains navigation (show title → seasons drill;
season title → full season page, only when not already listing it). **r1
reopened 1 finding, admitted:** a season seed's `parentRatingKey` is the SHOW
key, so while `selected` was null (loading, or failed/empty load) the Season
heading linked `onSeason(showKey)` — get_children(show) would list seasons as
episodes (the idv-s2 routing-guard violation). Fixed `cc9f060`: the season
link derives from EPISODE parents only. **r2 accepted clean.** Guards proven
red/green: `episode_and_season_rows_carry_parent_keys` (both Plex parsers +
Directory→Video map), `to_item_namespaces_parent_and_grandparent_keys`
(Plex), `to_item_namespaces_season_and_series_keys` (JF/Emby) — reverting the
mappings fails exactly these three. Verified on the Windows dev host: cargo
test 65, clippy at the 4-warning baseline, svelte-check 0/0, npm build clean;
post-bump `cargo check --locked` clean (0.1.35, `5ec20ad`). Frontend link/
routing behavior itself has NO automated guard (recorded gap) — owner
re-playtest is the check.

Loop idv-s3 CLOSED 2026-07-08: **accepted clean at r1, no findings** (codex
read-only, `guard_confirmed:false` — no JS unit runner; E2E harness is
Linux-only and awaits the DLS slice 2 re-home). Scope was **item-detail-view
AMENDED slice 3 — the uniform nav flip** (base `fdf0790`, head `74ff385`;
frontend-only, `src/routes/+page.svelte` +27/−42): library/home-rail clicks
route to the detail surface (movie/video → item info page; season/episode →
shared episode page; show keeps the seasons drill through `detail_key`), the
Continue Watching cover-flow center click calls `play` directly (click-to-play
unchanged), the context-menu "Info" entry is ungated (`devDetail` flag +
localStorage opt-in removed), and the poster-card hover play overlay + its CSS
are dropped (card clicks no longer play; the hero keeps its own overlay).
Verified on the Windows dev host: svelte-check 0/0, npm run build clean;
post-bump `cargo check --locked` clean (0.1.34, `e388a60`). NO automated
frontend guard (same recorded gap as idv-s2) — the owner playtest is the
behavioral check, and the E2E re-home (DLS slice 2) must also update scenarios
that assumed click-to-play. REMAINING for the feature: owner playtest → Plex
polish rounds; JF/Emby `item_detail` stays deferred (owner go required).

Loop dls-s1 CLOSED 2026-07-08: **accepted clean at r1, no findings** (codex
read-only, `guard_confirmed:false` — coder guard-proved red/green). Scope was
**drop-local-sources slice 1** (base `3a62ac4`, head `6855df5`): the single
turn-off-and-delete commit — 22 files, +297/−8087; ten Rust modules deleted,
15 commands + registrations + startup remount paths gone, Settings local/SMB/
SSH surfaces gone, server-only rank ladders, packaging deps dropped. Compat
rails guard-proven red/green: `config.rs
inert_local_family_config_round_trips_unchanged` (inert fields + legacy
SmbMount shape survive save) and `commands.rs
recents_from_removed_sources_are_filtered_at_read_time` (no dead hero cards;
config preserved). Windows-host CI green (cargo test 62, clippy at the
4-warning cfg baseline, svelte-check 0/0, build). Additionally an ULTRACODE
multi-agent audit (5 sweep lenses + adversarial verification, 13 agents) ran
pre-commit: 8 findings, all refuted as inert; 4 hardened anyway (velasmb CSP
token, packaged SMB/local description strings, guard-test comment). REMAINING:
slice 2 (E2E re-home — Linux host), slice 3 (docs sweep), owner playtest.

Drop-local-sources PLAN-review loop CLOSED 2026-07-08: **accepted at r5**
(base=head per round: `ff6fb64`→`48a0883`→`4fcbb80`→`a46be0f`→`2533f09`; five
rounds, nine findings, all resolved — full trail in the plan's
`.agents/plans/drop-local-sources.md` `## Review log`, not restated here).
Scope: remove local/SMB/SSH sources entirely (owner decision 2026-07-08,
`.agents/decisions.md` "Vela is a multi-server client"). The loop hardened:
lib.rs startup restore/remount paths into slice 1; the full deletion inventory
(sshfs_status, is_local_family_id, proxy-session cleanup, pavao-sys/libc,
PKGBUILD sshfs optdepends, empty-state copy); one merged turn-off-and-delete
slice (dead_code clippy boundary); and the config preserve-on-save rail
(legacy migrator deleted + SmbMount legacy serde attrs round-trip). **Awaiting
owner approval before implementation.**

Loop idv-s2 CLOSED 2026-07-08: verified `[x]`, on `main`. Scope was **item-detail-view
AMENDED slice 2** (base `3acf581`, head `0ecd819`; owner amendment 2026-07-08 in the
plan: Plex-first, JF/Emby+local `item_detail` deferred, uniform nav flip later):
backend `detail_key` on merged `ItemDto` via a server-preferred detail rank in
`rank_backings` (idv-2/6; guard-proven red/green `merge_tests::*detail_key*`);
frontend `ItemDetail.svelte` (movie/video info page) + `SeasonDetail.svelte` (shared
episode page: full `get_children` paging per idv-4a, per-episode detail cache keyed
by selection per idv-4b) with silent sparse fallback from listing data on detail
`Err`; merged shows drill through `detail_key` (idv-5); dev-flagged context-menu
"Info" entry (localStorage `vela.devDetail`, or dev builds) — nav NOT flipped.
Two codex rounds: r1 reopened idv-s2-1 (LOW — episode Info inside an open season
page re-listed seasons as episodes; fixed `0ecd819`, `seasonKeyFor` trusts only a
list that owns the episode), r2 accepted clean. `guard_confirmed:false` both rounds
(read-only). Verified on the WINDOWS dev host: svelte-check 0/0, npm build, cargo
test 111 (Linux-gated tests excluded here), clippy clean vs the 13-warning Windows
dead-code baseline. NO automated frontend guard (no JS runner; E2E harness is
Linux-only) — recorded follow-up: an E2E detail scenario on the Linux host.
REMAINING for the feature: amended slice 3 (uniform nav flip), then polish;
JF/Emby + local `item_detail` deferred (owner).

Loop sort-1 CLOSED 2026-07-06: verified `[x]`, on `main`. Scope was **Library
sorting** (base `361c5b7`, head `19b2735`, three codex rounds: r1 reopened 3, r2
reopened 1, r3 accepted clean). The feature (owner-approved minimum set, folder
dropped): local `sort_and_page` now honors release-date/last-played/date-added
(slice `c368270`); `added_at_ms` on `ItemDto` + `Vfs::modified_ms` (mtime; Plex
`addedAt`; local walk) (`9a47d43`); the merged "All" view accepts addedAt /
lastViewedAt / originallyAvailableAt in `get_type_listing` + `merge_sort_page` +
frontend `TYPE_SORTS` (`21552c9`). codex findings, all real, all fixed + guard-proven
except the one accepted deferral:
- **r1 f1 (MEDIUM, DEFERRED):** local items don't overlay Vela recents onto
  `last_watched_at_ms`, so "Recently played" is a no-op on a local library. Accepted
  as a documented deferral (owner deprioritized local/SMB last-played; Plex-first).
  Follow-up: merge recents into local library items.
- **r1 f2 (MEDIUM, FIXED `c904c66`):** the persistent listing cache accepted schema-1
  entries (no `added_at_ms` → None) and `same_items` ignored `added_at_ms`, so
  "Recently added" sorted stale on first browse after upgrade and the background
  rewalk's real mtimes were seen as "no change" (no repaint). Fix: cache SCHEMA 1→2
  (discard + rewalk) + `added_at_ms` in `same_items`.
- **r1 f3 (MEDIUM, FIXED `c904c66`):** merged dedup adopted played/view_offset across
  backings but not the new timestamps, so a card fronted by a JF/local face sorted
  last despite a Plex backing carrying the value. Fix: adopt max `added_at_ms` /
  `last_watched_at_ms` across backings + preserve across the face swap; guard
  `dedup_adopts_timestamps_from_a_non_face_backing`.
- **r2 f1 (MEDIUM, FIXED `19b2735`):** Plex shows deserialize as `Directory` rows and
  `PlexDir` dropped `addedAt`/`lastViewedAt` (`From<PlexDir>` hard-coded None), so the
  merged TV view mis-ranked every Plex show. Fix: add both fields to `PlexDir` (serde)
  + carry through the conversion; guard `plexdir_carries_added_and_last_viewed_into_video`.
r3 accepted clean, no findings (`guard_confirmed:false` — codex read-only; the coder
guard-proved every pure sort + the two mapping fixes red/green). Full CI green (130
tests, clippy -D warnings clean, npm check + build clean). Same no-branches adaptation.
REMAINING: owner playtest — the sort dropdown (Title / Year / Recently added / Release
date / Recently played) on Plex libraries + the merged All view. NOTE: `folder` sort
DROPPED (owner: podcast/audio need, video-only Vela doesn't need it); JF + local
last-played population deferred (low value for a Plex-first owner).

Loop sspf-14 CLOSED 2026-07-06: verified `[x]`, on `main`. Scope was **Bug 5 P2 —
source naming + rename** (base `8e4f140`, head `5053d2b`, two codex rounds: r1
reopened, r2 accepted clean). Two code slices: `c83a1be` gives an added SMB
share / SSH folder a friendly default label (bare share / last remote-path
segment, disambiguated against existing local-family labels — pure
`unique_mount_name`/`last_path_segment`, unit-tested) instead of the URL-shaped
`server/share` / `host:remote_path`, plus an optional Name field in both add
forms (passed through the existing `name` param — no schema change). `55a6852`
adds `rename_smb_mount`/`rename_ssh_mount` (pure `rename_*_mount_in_config`
helpers, unit-tested; propagate the new label to the name copies seeded at add
time — the SMB share-root folder `path==""` and the SSH-fed local folder — only
when that copy still equals the OLD mount name) + an inline rename affordance in
the Connected tab. r1 sspf-14 (MEDIUM): the rename Save button stayed enabled on
a blank field, so clicking it (or Enter) surfaced the "A name is required." error
— a click terminating in an error-like state, which the Bug 5 UX ruling forbids.
Fix `5053d2b`: Save is disabled on a blank name (both rows) and `saveRename`
no-ops silently on empty (Enter can't error either); the backend still rejects an
empty name defensively. Full CI green (cargo test 118, clippy -D warnings clean,
npm run check + build clean); pure helpers guard-proven red/green by the coder
(codex ran read-only, so `guard_confirmed:false` — its value was the independent
code review that surfaced sspf-14). Same no-branches adaptation. **Bug 5 is now
COMPLETE** (P1 landed 0.1.27; P2 here). REMAINING: owner playtest — friendly
default labels + rename on the real NAS.

Loop sspf-13 CLOSED 2026-07-06: verified `[x]`, on `main`. Scope was **Bug 2 —
mpv hangs on seek over SSH** (base `61efc4e`, head `314d76c`, two codex rounds: r1
reopened, r2 accepted). SSH uses the raw sshfs mount (not the SMB proxy); its
single default SFTP channel head-of-line-blocks a seek's read behind the readahead
backlog → stalls on a latency link. Fix `2174d2e`: add `-o max_conns=4` (parallel
SFTP channels) to the sshfs options, with a unit guard + a hermetic loopback
sshd+sshfs mount/read test (owner chose the functional guard over latency-repro,
which localhost can't reproduce; the NAS playtest is the authoritative stall check).
`0bbff29` hardened the test's CI-portability skips. r1 sspf-13 (HIGH): `max_conns`
was added for ALL Unix, but macOS sshfs-mac (2.10) rejects it → a macOS SSH mount
would fail outright. Fix `314d76c` gates max_conns to Linux via
`sshfs_options_for(os)` (split on an explicit OS string so both branches are
testable from any host); guard-proven (making it unconditional fails the macOS
test). Same no-branches adaptation.

Loop sspf-12 CLOSED 2026-07-06: verified `[x]`, on `main`. Scope was **Bug 5 P1 —
Connected-tab triplication + erroring Remove** (base `ae9d2ff`, head `0a64cd0`,
two codex rounds: r1 reopened, r2 accepted). The slice: `9c3597a` excludes the
whole local family (`LOCAL_FAMILY_KINDS`) from the Connected registered-source loop
(drops the leaked smb/ssh source row + its erroring `remove_source` Remove);
`9379ec5` refuses to remove an SMB mount's last folder (a zombie zero-folder share)
with a guard-proven Rust test, and cascades a last-folder Remove to a full unmount
in the UI. r1 sspf-12 (MEDIUM): both frontend fixes shipped with no automated
guard, so the P1 dead-end could regress with CI green — and codex showed a hermetic
guard IS feasible (a **native** SMB mount, `mountpoint:""`, seeded in config renders
the Connected tab with no connection). Fix `0a64cd0` adds
`tests/e2e/scenarios/connectedtab.mjs` (asserts one SMB row, no leaked source row;
last-folder Remove cascades to unmount with no error), guard-proven headed by
reverting each frontend fix independently. Durable technique: the native mountless
SMB seed makes the Connected tab E2E-testable without SMB infra. Same no-branches
adaptation.

Loop sspf-10..11 CLOSED 2026-07-06: all verified `[x]`, fixes on `main`. Scope
was **Bug 3 — clicking a source dead-ends on empty Home** (frontend nav; code
`b9cca81`) — base `f8e6d81`, converged at head `6837157` after two codex rounds
(r1 reopened, r2 accepted clean). The b9cca81 slice put the empty-scoped-Home →
content auto-open at the tail of `selectSource()`; r1 found two real defects: sspf-10
(HIGH) — Home button and Back (`back()`→`goHome()` from a top-level section) still
dead-ended a scoped local source, and the selectSource early-return trapped the user
there; sspf-11 (MEDIUM) — reading `hubs`/`heroItems` right after `await
loadEverything()` could see a superseded Home load (concurrent `goHome()` bumps
`homeGen`), force-browsing a slow server source whose hubs hadn't arrived. Both
fixed in `6837157` by replacing the imperative check with a reactive `$effect`
that opens the first section when a scoped source's Home *settles* empty (no hubs
AND no hero/recents) with sections present, gated on `!loading` (covers source
click / Home / Back; never misfires mid-load or on a superseded load; keeps server
Home rails — the r1-finding-3 guarantee). Guard `tests/e2e/scenarios/sourcedeadend.mjs`
drives both directions plus the Home-button leg; guard-proven red/green (ran HEADED
— Xvfb absent on this host, owner-approved). sspf-11 is a superseded-load race,
covered by the `!loading` gate + analysis (the deterministic guards cover the
non-raced paths). Same no-branches adaptation.

Loop sspf-5..9 CLOSED 2026-07-06: all verified `[x]`, fixes on `main`. Scope was
**SMB seek Bug 1 sub-slice 3** (per-token SMB session reuse — the real seek fix;
code `05ed86b`) — base `21cd8909`, converged at head `ab3f74c` after **five codex
rounds** (r1-r4 reopened, r5 accepted). Each round banked a distinct, real,
guard-proven defect (a healthy converging loop, not a stall — the fixes built
toward a correct session-lifecycle model): r1 sspf-5 (a create after the play
released orphaned a session → generation-guarded commit, fix `c7211e6`) + sspf-6
(eviction freed a context under the registry lock → drop off-lock, fix `5a64172`);
r2 sspf-7 (sspf-5's release-bump left an ownerless generation a straggler could
store under → replaced with generation=which-play + active=is-it-live, fix
`dec0121`); r3 sspf-8 (a same-file replay keeps the session but play() installs the
owner only on success → release on play failure, fix `ada9f65`); r4 sspf-9 (that
on-failure release ran a blocking `smbc_free_context` on the async worker → moved
onto the blocking pool, fix `ab3f74c`). r5 **accepted** clean (guard_confirmed,
no comments) after a first attempt returned a fail-closed `invalid` (a codex
tooling/budget wrap-up, not a finding; re-prompted per the playbook). All
`Arc<SmbConnection>` drops verified off both the registry lock and async workers.
Same no-branches adaptation.

Loop sspf-4 CLOSED 2026-07-05: verified `[x]`, fix on `main`. Scope was **SMB
seek Bug 1 sub-slice 2** (write deadline on the proxy socket) — base `5c50044`,
head `8f41b90` after two codex rounds. r1 reopened sspf-4 (the 30s write
deadline broke a normal long mpv pause — ffmpeg reconnect is off by default, so
a mid-stream close hit premature EOF on resume); fix `8f41b90` enables ffmpeg
reconnect for the loopback proxy stream (`playback::proxy_reconnect_args`) and
raises the deadline default 30s→300s as a backstop; r2 **accepted** clean.
Same no-branches adaptation.

Loop sspf-1..sspf-3 CLOSED 2026-07-05: all verified `[x]`, fixes on `main`.
Scope was **SMB seek Bug 1 sub-slice 1** (`.agents/plans/smb-ssh-playtest-fixes.md`)
— base `adbeb867`, converged at head `401fd1bc` after four codex rounds (three
reopens, each a real distinct defect, all guard-proven). r1 reopened sspf-1
(token reuse serves a stale cached length → fix `08fef74`); r2 reopened sspf-2
(a late `store_len` repopulates a length a replay cleared, TOCTOU → per-token
generation guard, fix `79f3979`); r3 reopened sspf-3 (env-gated live probe
panics after connect went lazy → fix `401fd1b`); r4 **accepted** clean, no
comments. Each round banked a verifiable delta (healthy converging loop, not a
stall). Same no-branches adaptation.

Loop CLOSED 2026-07-05: cw-1..cw-3 all verified `[x]`, fixes on `main`.

Loop e2e-10 CLOSED 2026-07-05: eh-15 verified `[x]`. Scope was E2E slice
11 (mark-unwatched round-trip; base `d307494`, head `7c899be`); codex
admitted 1 guard-strength finding (eh-15) at intake, extended to both
badge legs. Fix `6db391c` gates each badge assertion on a later
`/Users/{u}/Items` refetch then asserts a present card; guard-proven with
a `drop-after-unwatch` mock (old scenario PASSES the dropped card, fixed
scenario FAILS), and accepted by codex (analytical guard-confirm). An
independent 3-lens adversarial pre-review (all `refuted:false`) refined
the rationale: the optimistic *watched* card never paints (batched Svelte
flush), so the load-bearing hole is the unwatch leg's missing-card wait.
Same no-branches adaptation.

Loop e2e-9 CLOSED 2026-07-05: eh-14 verified `[x]`. Scope was E2E slice
10 — base `7c7a394`, head `5742789` (merged All view scenario); codex
admitted 1 guard-strength finding, fixed and verified. Same no-branches
adaptation.

Loop e2e-8 CLOSED 2026-07-05: eh-13 verified `[x]` after the loop's first
reopen→fix→accept round-trip (reviewer caught a reversed-range crash path
the first fix missed). Scope was E2E slice 9 — base `d3a79de`, head
`ccc6270` (watch-state scenario + mock stream/check-in routes). Same
no-branches adaptation.

Loop e2e-7 CLOSED 2026-07-05: eh-12 verified `[x]`. Scope was E2E slice 8
— base `4ffc272`, head `c706228` (mock-Jellyfin leg + mark-watched
scenario + cleanup hook + plan extension); codex admitted 1 mock-fidelity
finding, fixed and verified. Same no-branches adaptation.

Loop docs-2 CLOSED 2026-07-05: clean pass, no findings. Scope was the
artifact-manifest refresh — base `c1f2b65`, head `7e08272` (docs only).

Loop docs-1 CLOSED 2026-07-05: clean pass, no findings. Scope was the
README test-workflow section — base `b6063e8`, head `36b0a6f` (docs only;
every documented command was live-verified the same day).

Loop app-1 CLOSED 2026-07-05: clean pass, no findings. Scope was slice 7
— base `24de4ee`, head `e7c5231` (resolve_stream onto the blocking pool +
repo-map P0-audit note). Same no-branches adaptation.

Loop e2e-6 CLOSED 2026-07-05: clean pass, no findings. Scope was E2E
slice 6 — base `ee757e2`, head `fc902f4` (search scenario + driver
type()). Same no-branches adaptation.

Loop e2e-5 CLOSED 2026-07-05: eh-11 verified `[x]`. Scope was E2E slice 5
— base `ec69de0`, head `9274ac2` (queue auto-advance scenario + shared
seedLocalMedia helper); codex admitted 1 flakiness finding, fixed and
verified. Same no-branches adaptation.

Loop e2e-4 CLOSED 2026-07-05: eh-10 verified `[x]`. Scope was E2E slice 4
+ the app fix it surfaced — base `e91cbcf`, head `2f5bba8` (`4527613`
eh-10 local-resume fix, coder-filed with the resume scenario as guard;
`2f5bba8` helpers + resume scenario). The codex batch pass over the slice
itself returned NO material issue — recorded as a clean pass. Same
no-branches adaptation.

Loop e2e-3 CLOSED 2026-07-05: eh-8..eh-9 verified `[x]`. Scope was E2E
slice 3 — base `ca0e9da`, head `ee01101` (curation scenario + ctx.restart
in the runner); codex admitted 2 guard-strength findings, both fixed and
verified. Same no-branches adaptation.

Review pass 2026-07-05 (codex, read-only, base `ca0e9da` head `ee01101`,
loop e2e-3): 2 candidates, 2 admitted (eh-8, eh-9), 0 declined.

Loop e2e-2 CLOSED 2026-07-05: eh-5..eh-7 all verified `[x]`, fixes on
`main`. Scope was E2E slice 2 + the app fix it surfaced — base `8ebbde1`,
head `d2be263` (`b4b4ebb` eh-5 hero fix, coder-filed with the playback
scenario as its guard; codex batch pass admitted eh-6 flaky-race and eh-7
quit-vs-EOF false-green, both fixed and verified). Same no-branches
adaptation.

Review pass 2026-07-05 (codex, read-only, base `8ebbde1` head `d2be263`,
loop e2e-2): 2 candidates, 2 admitted (eh-6, eh-7), 0 declined.

Loop e2e-1 CLOSED 2026-07-05: eh-1..eh-4 all verified `[x]`, fixes on
`main`. Scope was E2E harness slice 1 (base `23f6857`, head `34d3412`);
codex admitted eh-1/eh-2, and live diagnosis during eh-1 verification
surfaced two coder-filed findings (eh-3 unbounded requests, eh-4
Wayland-focus screenshot hangs — the root cause of every observed hang),
both fixed and verified in the same loop. Same no-branches adaptation as
the cw loop: one finding ↔ one commit ↔ one verdict.

Prior loop (cw, CLOSED): scope was the 2026-07-04 delegation batch
`ec94715..a055556` — SMB share-root auto-add (`f05919e`) and Continue
Watching curation slices 1-3 (`d2ea1a7`, `cf5af95`, `d259213`). Review
dispatches pinned (base = ec94715, head = a055556) for the batch pass, and
(base = pre-fix main head, head = fix commit) per finding.

## Legend
- `[ ]` Admitted, open (not yet started)
- `[~]` In progress / pending review
- `[x]` Verified
- `[!]` Contested — awaiting owner adjudication
- `[-]` Declined at intake

## Findings

| ID | Severity | Impact (one line) | Status | Fix commit |
|----|----------|-------------------|--------|------------|
| cir-1 | MEDIUM | Pre-split recovery can promise preserved connections, then require every server to be reauthorized | resolved by owner; review waived | `e08ce44` |
| dlr-s8-4 | MEDIUM | Package collection can republish stale installers | `[x]` | `bff2905` |
| dlr-s8-3 | MEDIUM | Live Jellyfin can fail on Home before a real library renders | `[x]` | `5532e93`, guard `8366b4f` |
| dlr-s8-2 | MEDIUM | E2E reuses a skewed WebKit driver despite an exact packaged match | `[x]` | `ec7c43e` |
| dlr-s8-1 | MEDIUM | Local package scripts can install/build with an unpinned Node/npm pair | `[x]` | `4cba5db` |
| fwer-1 | HIGH | Failed watch edit can blank/lose the loaded grid and manufacture a view failure | `[x]` | `b5c170a` |
| dlr-s1-1 | MEDIUM | Windows release cannot run the direct npm.cmd version assertion | `[x]` | `adc0104` |
| lrs-1 | MEDIUM | Empty-Home redirect's navEpoch bump suppresses the refresh failure banner; user lands in a stale library silently | `[x]` | see log |
| lrs-2 | MEDIUM | Refresh case 5 passes with the content-leg navEpoch gate removed (loadMore reads live state) | `[x]` | see log |
| lrs-3 | MEDIUM | Refresh case 14 omits the plan's reverse-ordering phase: leg-failure generation ownership unguarded | `[x]` | see log |
| lrs-4 | MEDIUM | The r1 `loading` fix has no guard; a stranded skeleton blocks the empty-Home redirect undetected | `[x]` | see log |
| lrs-5 | MEDIUM | Scan stale-FAILURE gate unguarded; mock consumes failNextItemRefresh at respond time so the case can't be written | `[x]` | see log |
| lrs-6 | MEDIUM | scan_url never tested with a hostile id; raw interpolation would stay green on an admin-credentialed POST | `[x]` | see log |
| lrs-7 | MEDIUM | scan_query assertion is tautological; a destructive ReplaceAllMetadata=true refresh stays green | `[x]` | see log |
| lrs-8 | MEDIUM | Refresh case 13's deferral assertion runs before the fallback's Home fetch settles — vacuous | `[x]` | see log |
| br-1 | MEDIUM | Resume scenario green off the server offset — recents-fallback regressions invisible | `[x]` | `8c596d0` |
| br-2 | MEDIUM | Mock search ignores IncludeItemTypes/Recursive — search-contract regressions pass | `[x]` | `36dec5d` |
| br-3 | LOW | bump.sh leaves package-lock version stale; npm install dirties fresh checkouts | `[x]` | `88ab605` |
| cw-1 | MEDIUM | Merged items (local front, server watch key) survive mark-watched/remove in the hero | `[x]` | `5ce26db` |
| cw-2 | LOW | Registry lock held across Plex removal await stalls unrelated UI up to 15s | `[x]` | `07167f1` |
| cw-3 | LOW | Failed play clears a removal tombstone; item wrongly returns to hero | `[x]` | `f767ae4` |
| eh-1 | MEDIUM | Ctrl-C orphans the driver/app process group and blocks the next run on port 4444 | `[x]` | `25757ea` |
| eh-2 | MEDIUM | Mixed valid+unknown scenario filter exits 0 without running the unknown one | `[x]` | `404f86a` |
| eh-3 | MEDIUM | Unbounded driver requests turn any stall into an opaque 300s hang | `[x]` | `0945104` |
| eh-4 | HIGH | Screenshots hang whenever the test window opens unfocused on the live desktop | `[x]` | `cfe6ee4` |
| eh-5 | HIGH | Local-only setups never see the Continue Watching hero (hub-gated render path) | `[x]` | `b4b4ebb` |
| eh-6 | MEDIUM | Playback scenario races the seeded source render — flaky false-red | `[x]` | `4f5abd9` |
| eh-7 | MEDIUM | Quit-vs-EOF indistinguishable in the playback guard — false-green | `[x]` | `dd5cec9` |
| eh-8 | LOW | Curation restart leg passes without exercising tombstone application | `[x]` | `ebf8162` |
| eh-9 | LOW | PID restart guard: overlap false-green, foreign-Vela false-red | `[x]` | `4b24550` |
| eh-10 | HIGH | Continue Watching restarted local-family items from 0:00 | `[x]` | `4527613` |
| eh-11 | MEDIUM | Queue scenario: clip A's EOF races the UI window — flaky false-red | `[x]` | `2eabf26` |
| eh-12 | MEDIUM | Mock Jellyfin ignores the query contract — client regressions pass silently | `[x]` | `32c01e2` |
| eh-13 | MEDIUM | Mock stream Range edges crash the runner / send invalid 206s | `[x]` | `526f511`+`d5e1b04` |
| eh-14 | LOW | Merged-view override assertion accepts any key/value — wrong persist stays green | `[x]` | `2b8becb` |
| eh-15 | MEDIUM | Watched-badge waits satisfied by optimistic UI, not post-refetch state | `[x]` | `6db391c` |

Review pass 2026-07-05 (codex, read-only, base `ec94715` head `a055556`):
3 candidates, 3 admitted, 0 declined.

Review pass 2026-07-05 (codex, read-only, base `23f6857` head `34d3412`,
loop e2e-1): 2 candidates, 2 admitted, 0 declined; plus 2 coder-filed
findings admitted during the loop (eh-3, eh-4). All 4 verdicts: accepted,
guard_confirmed (codex, manual-check mode — no JS unit runner in repo).

Marker Slice 1 CODE review 2026-07-25: `codex` at literal slug `gpt-5.6-sol` /
xhigh (owner-named inline, session-only — no map resolution, and not written to
the harness cache), MCP transport, read-only sandbox, over exact range
`e7ea7dca8ee7ed730bbc22efd9df5fff8e2785f3..c7aa9637c34b75350c20b41c29415fa8be06526c`.
Schema-valid verdict with both pins echoed back and matched. 2 candidates, 2
admitted, 0 declined. Both concern best-effort marker I/O sitting on the
playback critical path; neither disputes the marker model or the parsing.

| ID   | Severity | Impact (one line)                                                     | Status | Commit | Reviewer |
|------|----------|-----------------------------------------------------------------------|--------|--------|----------|
| mk-1 | MEDIUM   | Stalled Jellyfin marker endpoint delays mpv launch by the 15s timeout  | `[x]`  | `be32bde` | codex/gpt-5.6-sol/xhigh/inline |
| mk-2 | MEDIUM   | A Plex server rejecting `includeMarkers=1` loses playback, not markers | `[x]`  | `2971672` | codex/gpt-5.6-sol/xhigh/inline |

Both fixes are independently red-proven and the full canonical dual-side set
passed at version 1.0.7 with 271 Rust tests. No follow-up review was
dispatched, so no clean verdict is claimed for the repaired code.

Transcoding slices 1-2 CODE review 2026-07-25: `codex` at its own default model
and effort (the owner dispatched "codereview with codex, no model or effort
specified", so no override was sent), MCP transport, read-only sandbox, over
exact range
`72e0f48f6c7ddeda603cea253951c4a93932e709..b94fcd13ae2a6596937b57e6acdc622560e848e0`.
Schema-valid verdict, both pins echoed. 2 candidates, 2 admitted, 0 declined.

| ID   | Severity | Impact (one line)                                                    | Status | Commit | Reviewer |
|------|----------|----------------------------------------------------------------------|--------|--------|----------|
| tr-1 | HIGH     | Settings offers a quality control that playback silently ignores     | `[x]`  | `cdaa147` | codex/default |
| tr-2 | MEDIUM   | Plex transcode requests ask about copy zero, not the selected version | `[x]`  | `c08d27d` | codex/default |

Both fixes are independently red-proven and the canonical dual-side set passed
at 1.0.16 with 292 Rust tests and 53 Node tests. No follow-up review ran, so no
clean verdict is claimed for the repaired code. tr-1 also exposed that
`package.json`'s `check` script names its test files explicitly, so a new file
under `tests/` gates nothing until it is added there.

## 2026-11-17 — the release's test pass (codereview codex)

Record: `codereview-2026-11-17-testpass.md`. One hunt so far, over
`35d6757..f2dcbc3` (Home's first refresh after a clean end, `2ab8ac5`;
the Windows suite's DevTools port, `94662e3`; pl-9's test): three
candidates, three admitted (1 MEDIUM, 2 LOW), repaired (`c3ea91d`,
`834a82a`). A second, over `f2dcbc3..019c08b`: four admitted (tp-4 to
tp-7: 2 MEDIUM, 2 LOW), repaired (`1342e6a`, `f29d77c`, `d1cc1b3`,
`d48bc08`). A third, over `019c08b..dc3c9e8`: one LOW (tp-8), repaired
(`6f92baa`); a fourth, over that repair: one LOW (tp-9), repaired
(`17893e6`); a fifth, over that, was clean. A sixth, over the marker
script's repair (`27f6cdf..0357eec`), was clean; a seventh, over two test
commits (`0357eec..5d83c72`): three admitted (tp-10 to tp-12: 2 MEDIUM,
1 LOW), all against guards that read workflow text, repaired together
(`311347e`); an eighth, over the boot repair and `playlistedit`'s wait
(`311347e..aa8c0b0`), was clean.

## 2026-11-16 — the embedded player on Windows and macOS (codereview codex)

Record: `codereview-2026-11-16-platforms.md`. Six hunts: the Windows
host (`8c40ff8..6b206ec`), the macOS host (`4fe60b8..623ec17`), the
fixes `c49be2a` and `ca07bfa`, the macOS HDR slice (`ad65c4d..49f2c3c`),
the macOS packaging (six commits in `9ec9991..bffc3a4`), the Windows
packaging (three commits in `e54b302..4fe60b8`). 13 candidates, 13
admitted (1 HIGH, 9 MEDIUM, 3 LOW), 0 declined; then two hunts over the
fixes (`ca07bfa..3061b52`) found six more (pl-14 to pl-19, MEDIUM). All
closed (`ca07bfa`, `49f2c3c`, `41d47c4`, `9833fc1`, `e93402e`,
`e1cf5f2`, `9dc0b0e`, `e740bf4`, `4d511a2`, `2e3913d`, `34fd3a3`,
`41b4c79`, `9a92d54`, `8e036cb`, `cf09211`, `0b2099a`, `91c72f6`; pl-9,
tests only, in the release's test pass: `50b8893`); pl-11 leaves FFmpeg's own
loader's path open on purpose (its section says why). Two hunts over
pl-14 to pl-19's repairs found pl-20 to pl-22 (2 MEDIUM, 1 LOW), repaired
by the working agent (`09c42c0`, `0352976`, `2bc6e3c`); an eleventh hunt
over those found pl-23 to pl-26 (3 MEDIUM, 1 LOW; pl-25 reverses pl-22),
repaired by the working agent (`15a6be0`, `b7b035e`, `a2f9673`,
`35d6757`); a twelfth hunt over those was clean.
