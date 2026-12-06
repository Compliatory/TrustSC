# Shared MedUI conformance baseline

TrustSC pins the MedUI `0.4.0` candidate at `0872dfa7e493b474b02005b7d25ec810252dec33` (the merge of
the stack Compliatory/MedUI#52 to #57, MEDUI-DEC-009 to 018; [#237](https://github.com/Compliatory/TrustSC/issues/237)).
It moved from `0.3.0` (`401bdcb`, tagged `v0.3.0-rc.2` and `v0.3.0`). The exact commit in
[`medui-conformance.toml`](../../medui-conformance.toml) controls both CI's checkout and the test
harness, and the interoperability comparison reads its corpus from the same commit (a test requires
it). **Not a conformance claim for the whole corpus:** at this pin 97 of the 127 compiler cases pass,
25 fail and 5 cannot be judged yet; every one of them is listed, with the issue that owns it, in
[Known outcomes](#known-outcomes-at-the-040-candidate). The earlier adoption is tracked by
[MduX #335](https://github.com/Compliatory/MduX/issues/335).

## Declared coverage

| Capability | TrustSC gate | Boundary |
|---|---|---|
| Syntax | All 13 pinned cases, through `parse` | Expectations come from the pinned `case.json` files, including codes, lines and columns. |
| Semantics | All 61, through `parse` then `analyze` with the case's `inputs` | An unknown `inputs` key, or a member the case schema would refuse, fails the case. |
| Layout | All 41, through `parse`, `analyze` over the source's own names, then `resolve_layout` on the declared surface | The text-budget and image-size cases carry inputs that no check reads yet: see [Case inputs](#case-inputs). |
| Safety | All 12, through `parse` then `validate_safety` | |
| Diagnostic positions | `full` | 1-based line and UTF-8 byte column are checked against every case. Conditions with no source anchor (build options, an edited AST) report neither. |
| Observation profiles | RENDERED and EVIDENCE claimed; the others not | See [Profiles](#profiles). No profile or pixel-equivalence claim follows from the compiler cases. |

The harness reports the count per phase and what every case came to: 97 passed, 25 known failures,
5 not judged (of 127). It fails if the checkout is absent in CI, its revision differs from the
manifest, a claimed phase has no adapter or no passing case, an observation of an unlisted case
disagrees with the corpus, or a listed case turns out to pass. Regression tests tamper with one
expectation per phase, claim an unsupported phase, and feed the known-outcome comparison an
unlisted failure, a listed case that passes and a stale entry. CI exposes this gate as a named step
before the broader test suite.

### Case inputs

The 0.4.0 case schema adds four `inputs` members (MEDUI-DEC-012, 015, 018): `imageSizes`, `charsets`,
`textMeasurements` and `lineMetrics`. The harness reads each as strictly as the schema states it (exact
members, positive sizes, no duplicate or empty names) and keeps it on the case, so a check can use
it; an unknown member or a malformed value fails the run instead of being skipped. `lineMetrics` and `textMeasurements` are read by the text budget of MEDUI-DEC-012
(`check_supplied_text_budget`, [#247](https://github.com/Compliatory/TrustSC/issues/247); the decision is in the
[ADR-010 amendment](../adr/ADR-010-medui-i18n-and-text-budget-policy.md)). **No check reads the other two yet.**
The image rule needs `MEDUI-E055` ([#239](https://github.com/Compliatory/TrustSC/issues/239)), and a
declared charset needs the analyzer to accept a product-declared one
([#238](https://github.com/Compliatory/TrustSC/issues/238)). Until then a case that carries an unread
input is classified so that it cannot pass for what it did not show:

- accepted while the contract accepts it: **not judged** (an acceptance proves nothing about a rule
  that needs the input);
- a disagreement with the contract: **not judged**, because it may stem from not reading the input;
- refused exactly as the contract pins (code, line, column): passed, the refusal being observed.

`CONSUMED_LOGICAL_INPUTS` in `shared_conformance.rs` is the one list of inputs a check reads. Adding an
input to it makes the not-judged cases that carry it fail the run until they are listed as failures
or removed, so a consumer cannot be added without its cases being decided.

### Compiled observables (MEDUI-DEC-009)

A valid case that carries `expected.compiled` is also compared with the screen `resolve_layout`
compiles from the source's own `surface:`, in both the `layout` and the `safety` phase (the member
binds a consumer claiming either, wherever it appears). 23 of the 127 compiler cases carry it. Each
member that the case pins is checked on its own:

| Member | Comparison |
|---|---|
| `surface` | Resolved exactly. |
| `nodes` | The node set exactly: the same ids, kinds (`Panel` for a container's `<id>-background`) and `[x, y, width, height]` rectangles, none missing and none extra. |
| order | Only between two nodes whose rectangles share a pixel: the relative order the case lists must hold, which is the contract's rule that a background precedes every node it overlaps (even a positioned node written before its container), except an earlier child of a common `Overlay`. The order of nodes sharing no pixel is not compared. |
| `goldens` | A set keyed by node; each node's checks exactly as listed, which is de-duplicated and in the canonical order `Bounds`, `ColorHash`. The order of the entries is not compared. |

A case whose source is still refused fails before this comparison and is listed under the issue
that owns the refusal (#238). The compiler de-duplicates a node's checks and emits them in the
canonical order whatever the source wrote (`SAFETY-GOLDEN-SELECTION`,
[#244](https://github.com/Compliatory/TrustSC/issues/244)). Regression tests tamper with each observable in turn.

### Known outcomes at the 0.4.0 candidate

`KNOWN_FAILURES` and `KNOWN_NOT_JUDGED` in `crates/trustsc-ui-dsl-authoring/tests/shared_conformance.rs`
are the one reviewed list. Each line names an open issue and records what this implementation
reports for the case (`accepted`, or its diagnostics as `CODE@line:column`). The run fails for a case
that fails and is not listed, for a listed case that passes, and for a listed case that reports
something other than what was reviewed (a different code or position, a missing source, a crash), so
the list can only shrink and a known failure cannot get worse unnoticed. No expectation is skipped
or weakened: the 32 failures the issues count were the 25 below plus 7 of the 11 cases that were not judged.
The six text-budget cases are judged now and pass; 5 remain not judged (charsets, image sizes).

| Owner | Cases |
|---|---|
| [#238](https://github.com/Compliatory/TrustSC/issues/238) accept what the contract accepts | `LAYOUT-EMPTY-ROW`, `LAYOUT-EMPTY-SCREEN`, `LAYOUT-HEADER-ORDER`, `LAYOUT-POSITIONED-OVER-COLUMN-BACKGROUND`, `SAFETY-ANNOTATION-WITHOUT-CHECK`, `SAFETY-BARE-ANNOTATION-PROMOTES-REQUIREMENT`, `SAFETY-EMPTY-CHECK-LIST-PROMOTES-REQUIREMENT`; not judged: `SEMANTICS-DECLARED-CHARSET` |
| [#239](https://github.com/Compliatory/TrustSC/issues/239) registered diagnostic codes | `SEMANTICS-ANNOTATED-ROW`, `-ANNOTATED-ROW-REQUIREMENT`, `-BUTTON-WITH-ON-PRESS`, `-COLUMNS-ABOVE-LIMIT`, `-CRITICAL-BUTTON-WITH-SOURCE`, `-REPEATED-CODE`, `-STATE-COLOR-COUNT`, `-UNKNOWN-LAYOUT-KIND`; not judged: `SEMANTICS-UNKNOWN-CHARSET`, `LAYOUT-IMAGE-SIZE-MISMATCH`, `LAYOUT-IMAGE-FILL-SIZE-MISMATCH`, `LAYOUT-IMAGE-INTRINSIC-SIZE` |
| [#240](https://github.com/Compliatory/TrustSC/issues/240) containers and covering rules | `LAYOUT-COLUMN-CHILD-TOO-WIDE`, `LAYOUT-GRID-CHILD-LARGER-THAN-CELL`, `LAYOUT-OVERLAY-CHILD-LARGER-THAN-BOX`, `SAFETY-CONTAINER-COLORHASH`, `SAFETY-COVERED-ANNOTATED-NODE`, `SAFETY-COVERED-CRITICAL-BUTTON`, `SAFETY-COVERED-POSITIONED-NODE`, `SEMANTICS-ANNOTATED-CONTAINER-WITHOUT-BACKGROUND`, `SYNTAX-BACKGROUND-ID-COLLISION`, `SYNTAX-COLUMN-BACKGROUND-ID-COLLISION` |

Two of the not-judged charset cases fail whatever is done with their input (a valid source refused,
`MEDUI-E053` reported instead of `MEDUI-E035`); they stay "not judged" because the rule that
separates a missing input from a defect is mechanical, and they move to the failure list with the
issue that reads `charsets`. The 26 line-break vectors under `conformance/text/` (MEDUI-DEC-012)
all pass: `crates/trustsc-text-authoring/tests/shared_text_vectors.rs` runs them against
`break_lines`. The 32 `keyboard-*` vectors of `MEDUI-PROFILE-KEYBOARD/1` all agree
(`crates/trustsc/tests/shared_keyboard_vectors.rs`, run in CI), but the profile is **not claimed**:
it needs `MEDUI-PROFILE-INTERACTION`, whose vectors have no adapter yet, and the claim is the
maintainer's decision ([#241](https://github.com/Compliatory/TrustSC/issues/241) keeps that).
Two vectors (`remove`, `eligibility`) run through the node-level focus `Leave` because a compiled
screen has no scene change, and the one vector that asserts `caret` and `selection` is judged on
`text`, `outputs`, `focused` and `armed` only (the text model has no selection). The registered codes
`MEDUI-E036`, `E037`, `E055`, `E072` and `E073` are not declared yet; the same kind of list
(`KNOWN_UNREGISTERED_CODES`) names the issue for each.

## Profiles

Observation profiles are optional claims, separate from the compiler capabilities, made by the
`profiles` array of [`medui-conformance.toml`](../../medui-conformance.toml). A claim requires every
vector of that profile.

| Profile | Claim | Gate |
|---|---|---|
| `MEDUI-PROFILE-RENDERED` version 1 | Claimed | All 35 pinned vectors, rules R01 to R04, in `crates/trustsc-ui-verify/tests/shared_rendered_profile.rs` |
| `MEDUI-PROFILE-EVIDENCE` version 1 | Claimed | All 31 pinned vectors, rules E01 to E03, and the 29 pinned evidence contract documents, in `crates/trustsc-ui-verify/tests/shared_evidence_profile.rs` |
| INTERACTION, BINDING, PRESENTATION, PIXELS | Unclaimed | No adapter; a claim fails the suite |

What the RENDERED claim covers: the vectors' public observations judged through
`trustsc_ui_verify::arithmetic` (`rect_contained_by`, `inflate`, `could_be_blend`, `roi_digest`).
The decisions around those functions (empty ink, exact extent, a tint-exact sample, a missing
baseline, identity equality) are made by the test adapter.

What it does not cover: the `--verify-ui` checks. None of them is a shared rule
([ADR-026](../adr/ADR-026-locally-versioned-observation-profiles.md) §3), and no report carries a
shared profile claim (a report's `candidate_profile` names a candidate rule, not support for it).
The profile is `stable` upstream since 0.3.0, as is EVIDENCE; the claim says nothing about
captured pixels of any backend.

The adapter fails if the corpus is absent in CI, its revision differs from the manifest, the number
of vectors is not 35, a rule listed in `profiles/registry.json` has no vector, or an outcome
disagrees. The committed fixtures under
`crates/trustsc-ui-verify/tests/fixtures/rendered-wrong-outcome/` state wrong outcomes that it must
report. Both harnesses read the manifest and the corpus through the development-only crate
`tools/trustsc-conformance-support`.

What the EVIDENCE claim covers: `trustsc_ui_verify::evidence::aggregate_evidence` over typed
identities and rows. The test adapter reads them from the vectors' JSON; an identity with a missing,
extra or mistyped member cannot be held by the types and is failed there. For every identity in a
vector the adapter also requires the typed check and the pinned `$defs/identity` (plus the asset
order) to agree. The 29 contract documents are judged by the schema validator below, not by the
product function.

What it does not cover: the `--verify-ui` envelope
([operator guide](../verification/ui-verification.md#shared-evidence-envelope---medui-evidence-out))
is derived from the product checks and names the committed screen package as its `artifact`, but
the EVIDENCE claim is about the aggregation function only and does not extend to the envelope.
Since #188 no committed screen yields an envelope at all (see the operator guide), so CI no longer
checks one from a rendered run; it checks the emitter on a hand-built screen. The claim and its
vectors are unchanged.

0.3.0 also requires that a row under a shared check identity carry exactly the shared rule's outcome,
and that the producer's `configuration` token bind its ink-measurement ground and threshold and every
check parameter. The envelope's token binds neither the ground, the threshold nor the parameters yet
([#235](https://github.com/Compliatory/TrustSC/issues/235)).

The adapter fails if the corpus is absent in CI, its revision differs from the manifest, either
count differs, a rule listed in `profiles/registry.json` has no vector, or an outcome disagrees.
The committed fixtures under `crates/trustsc-ui-verify/tests/fixtures/evidence-invalid/` must be
rejected and those under `evidence-wrong-outcome/` state outcomes that it must report.

## Schema validation

`tools/trustsc-conformance-support` ports the contract's reference checker,
`tools/schema_check.py`, so that documents are judged against the schemas of the pinned checkout
without a schema or regular-expression dependency. It fails closed: a keyword, keyword form, type,
reference or `pattern` it does not implement is a problem with the schema, and no document passes
it. Patterns are matched by a hand-written equivalent of each one the pinned schemas contain, with
ECMAScript anchoring, so a new pattern upstream fails the gate until it is added.

The gate `tools/trustsc-conformance-support/tests/manifest_contract.rs` runs the 35 pinned
consumer-manifest contract cases against `schemas/consumer-manifest.schema.json`, validates
TrustSC's own `medui-conformance.toml` against it, and checks that every pinned schema is within
the supported subset. It makes no claim about the other contract cases. The 0.4.0 schemas added
`contains` and four patterns (including the `local_extensions` entry and proposal grammar), which
the validator now implements. The MEDUI-DEC-010 rules a schema cannot state (an entry the pin
defines, refuses or reserves, a grammar name, a member on a field that is not a closed set, a repeated
entry, a `MEDUI-DEC-NNN` the pin lacks) are applied by the same validator, from the pinned
`spec/component-model.md` and `decisions/`; all 35 cases run and agree, and none is set aside.

## Machine-readable diagnostics

`trustsc-medui-check --format=json` is the tool that emits the shared `{tool, findings}` envelope
of `schemas/diagnostic.schema.json`. MedUI Studio's HTTP API is not an envelope producer: its
responses embed `diagnostics` arrays whose members follow the envelope's finding shape
(`fixHint`, lowercase `severity`, `0` for an unknown position). Findings about a file carry its
repository-relative path; findings about unsaved, in-memory source carry the placeholder
`<memory>`, so that `file` is never the empty string the schema forbids.

## Diagnostic registry at this pin

| Codes | Status |
|---|---|
| E003, E004, E010–E017 | Implemented |
| E030–E035 | Implemented |
| E050–E054 | Implemented |
| E070, E071 | Implemented |
| E036, E037, E055 | Registered by the 0.4.0 candidate, not declared: [#239](https://github.com/Compliatory/TrustSC/issues/239) |
| E072, E073 | Registered by the 0.4.0 candidate, not declared: [#240](https://github.com/Compliatory/TrustSC/issues/240) |
| E000, E001, E002 | Not applicable: no recipe reader (screens are compiled from `build.rs`) |

Conditions the contract does not register are local extensions with their own identity
(`diagnostic::local_code`). They are part of no claim and are labelled below. The pinned `diagnostic.schema.json` admits
only `MEDUI-E` codes, so a finding carrying a local code does not validate against it.

| Local code | Condition |
|---|---|
| `TRUSTSC-X001` | unsupported screen `layout` kind |
| `TRUSTSC-X002` | numeric template defined by more than one display package |
| `TRUSTSC-X003` | `Image` size differs from the intrinsic size |
| `TRUSTSC-X004` | `states` and `colors` differ in length |
| `TRUSTSC-X005` | build surface empty or different from `surface:` |
| `TRUSTSC-X006` | a required baked package cannot be loaded, is incomplete or is inconsistent |
| `TRUSTSC-X007` | the generated module cannot be written |
| `TRUSTSC-X008` | a later node covers, even partially, a node that has a golden reference, or a `CriticalButton` ([ADR-029](../adr/ADR-029-nested-containers-column-grid-overlay.md) §8) |

## Local dictionary extensions

An entry TrustSC accepts or emits that the pinned release does not define is a local extension,
defined in [ADR-025](../adr/ADR-025-component-admission-criteria.md#local-extensions). It is no part
of any conformance claim. Each one is listed here and in
[`component-inventory.json`](component-inventory.json) with the same proposal, and declared in the
`local_extensions` key of [`medui-conformance.toml`](../../medui-conformance.toml)
(MEDUI-DEC-010) when it has one; `trustsc-docs-lint check` fails when the places disagree. A
proposal is a MedUI issue or pull request URL or a `MEDUI-DEC-NNN` record, or `none`: an entry
nothing upstream proposes is **not declared**, because the manifest schema accepts no other
reference and TrustSC does not invent one.

| Entry | Proposal | Upstream state | Introduced by |
|---|---|---|---|
| `TRUSTSC-X001` | none | not declared: no upstream proposal filed | #67 |
| `TRUSTSC-X002` | none | not declared: no upstream proposal filed | #67 |
| `TRUSTSC-X003` | MEDUI-DEC-015 | declared; the pin registers the condition as `MEDUI-E055`, which #239 emits instead | #67 |
| `TRUSTSC-X004` | MEDUI-DEC-015 | declared; the pin registers the condition as `MEDUI-E036`, which #239 emits instead | #67 |
| `TRUSTSC-X005` | none | not declared: no upstream proposal filed | #67 |
| `TRUSTSC-X006` | none | not declared: no upstream proposal filed | #67 |
| `TRUSTSC-X007` | none | not declared: no upstream proposal filed | #67 |
| `TRUSTSC-X008` | MEDUI-DEC-011 | declared; the pin registers the condition as `MEDUI-E072`, which #240 emits instead | #106 |

`Column`, `Grid` and `Overlay` were labelled here until the 0.4.0 candidate: MEDUI-DEC-011 defines
them, with their fields and named values, so the pin now covers them and their labels were removed
from the manifest, this table and the inventory (`"contract": "pinned"`). The compiler still solves
them as [ADR-029](../adr/ADR-029-nested-containers-column-grid-overlay.md) says; where the corpus
pins another outcome the case is in the [known list](#known-outcomes-at-the-040-candidate) (#240).

Three codes are still emitted although the pin has a registered code for the same condition. They
stay declared, citing the decision that adopted the condition, until #239 and #240 emit the
registered code and delete their rows (MEDUI-DEC-010 item 6 asks a re-pin that defines an entry to
remove it). The five undeclared codes have no counterpart in the pin and no upstream issue; filing
one, with the reference then written in the table, the inventory and the manifest, is a maintainer
decision (#245). The shared-conformance test declares nothing itself: it reads the manifest key and the
`none` rows of this table and checks every one of those entries against the pinned dictionary
(`compiler_tables_match_the_pinned_specification`), and
`trustsc-conformance-support` applies the MEDUI-DEC-010 rules of the pinned manifest contract (a
pinned, refused, grammar or reserved name, a repeated entry, an unknown decision) to the manifest
and to every case of `conformance/contracts`: all 35 consumer-manifest cases run and agree.

## Compiler behaviour notes

A name that the pinned contract does not define and TrustSC has not labelled is refused like any
unknown name: `MEDUI-E011` for a component, `MEDUI-E013` for a field, `MEDUI-E034` for a named
value, whatever a newer contract release says about it.

`on_press` and `format` accept only the contract's bare members (`NoOp`, `TriggerHalt`,
`TimeSeconds`, `DateTimeSeconds`). The former `SystemEvent.` spelling is `MEDUI-E034`.
A text key must have an approved string in every locale of the standard text package.

Input the compiler would not use is refused rather than dropped: an unknown `layout:` entry or
annotation argument (`MEDUI-E013`), and a missing or repeated `;`, a repeated layout entry, content
after the layout block or the annotation, an empty list element or a missing closing brace of the
screen (`MEDUI-E010`). The pinned contract has no case for these. The reference parser at its pinned
revision also requires the `;`, but it ignores unknown layout entries and annotation arguments,
accepts `cv_check: Bounds` without brackets and an annotation on its component's line (both refused
here), so those differ between the two.

A field written twice on one component or container, with the same value or another, is refused
(`MEDUI-E010`) at the key of the second occurrence. `surface:` and `layout:` are likewise written
once. The pinned contract has no rule or case for a repeated field. The reference parser at its
pinned revision accepts one and reads the first value (it reports `MEDUI-E014` only for a repeated
`id:` with the same value, or with a value another node uses), so it accepts sources refused here.

Duplicate-ID checking compares authored ids in source order, including a Row whose ID appears after
its children.
Studio distinguishes missing/unreadable files (E003) from invalid UTF-8 (E004) on detail, frame and
proposal endpoints; valid UTF-8 syntax errors retain their original source text and hash for editing.
The gate's disagreement negative loads its source and runs a positive control before catching the
inverted expectation, then checks the exact mismatch message.

## Reproduction and review

Check out the exact MedUI commit above, then run from TrustSC:

```sh
export MEDUI_CONFORMANCE_DIR=/path/to/pinned/MedUI
CI=1 cargo test --locked -p trustsc-ui-dsl-authoring --test shared_conformance -- --nocapture
CI=1 cargo test --locked -p trustsc-ui-verify --test shared_rendered_profile -- --nocapture
CI=1 cargo test --locked -p trustsc-ui-verify --test shared_evidence_profile -- --nocapture
CI=1 cargo test --locked -p trustsc-conformance-support --test manifest_contract -- --nocapture
CI=1 cargo test --locked -p trustsc-text-authoring --test shared_text_vectors -- --nocapture
cargo test --locked -p trustsc-ui-dsl-authoring -p trustsc-medui-check
```

Paired consumer heads and results belong in
[MduX's results table](https://github.com/Compliatory/MduX/blob/develop/docs/roadmap.md#314-per-capability-conformance-results).
A shared pin permits a shared baseline for the four compiler phases at full position precision and
for the RENDERED and EVIDENCE profiles, which both claim.
Joint maintainer review of the paired results is still required before MduX #335 is signed off.

Impact is potentially safety-relevant: the compiler now refuses a `@safety_critical` `Button` or
`TextInput` without a requirement and reports every diagnostic at its source position, without
changing the generated module of an accepted screen. The affected interfaces are the host compiler,
checker and Studio. No device risk-control implementation changes here, and no certification or
production-readiness claim is made.
