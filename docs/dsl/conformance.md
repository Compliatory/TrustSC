# Shared MedUI conformance baseline

TrustSC adopts MedUI `0.3.0` at
`401bdcb69fab413f2926e2965c54d231cff2df3f`, tagged `v0.3.0-rc.2` and `v0.3.0`
(Compliatory/MedUI#36). The exact commit in
[`medui-conformance.toml`](../../medui-conformance.toml) controls both CI's checkout and the test
harness. This adoption is tracked by [MduX #335](https://github.com/Compliatory/MduX/issues/335).

## Declared coverage

| Capability | TrustSC gate | Boundary |
|---|---|---|
| Syntax | All 5 pinned cases, through `parse` | Expectations come from the pinned `case.json` files, including codes, lines and columns. |
| Semantics | All 17, through `parse` then `analyze` with the case's `inputs` | An unknown `inputs` key fails the case. |
| Layout | All 3, through `parse`, `analyze` over the source's own names, then `resolve_layout` on the declared surface | The corpus has no text-budget or image case. |
| Safety | All 2, through `parse` then `validate_safety` | |
| Diagnostic positions | `full` | 1-based line and UTF-8 byte column are checked against every case. Conditions with no source anchor (build options, an edited AST) report neither. |
| Observation profiles | RENDERED and EVIDENCE claimed; the others not | See [Profiles](#profiles). No profile or pixel-equivalence claim follows from the compiler cases. |

The new pin adds three syntax cases to the two previously checked. Duplicate authored IDs now fail
while parsing, across root components, Rows and their children; the compiled-node check remains
necessary for synthesized panel IDs and caller-edited ASTs. Invalid UTF-8 now produces `MEDUI-E004`
at its source line and byte column, through the public byte parser, file compiler, checker and Studio file endpoints. I/O failures remain
`MEDUI-E003`.

The harness reports the count per phase and all executed and unclaimed cases: 27 of the 27 compiler
cases execute. It fails if the checkout is absent in CI, its revision differs from the manifest, a
claimed phase has no adapter or no cases, or an observation disagrees with the corpus. Regression
tests tamper with one expectation per phase and claim an unsupported phase. CI exposes this gate as
a named step before the broader test suite.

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

The gate `tools/trustsc-conformance-support/tests/manifest_contract.rs` runs the 10 pinned
consumer-manifest contract cases against `schemas/consumer-manifest.schema.json`, validates
TrustSC's own `medui-conformance.toml` against it, and checks that every pinned schema is within
the supported subset. It makes no claim about the other contract cases.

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
of any conformance claim. Each one is labelled here, by a comment line in
[`medui-conformance.toml`](../../medui-conformance.toml) and in
[`component-inventory.json`](component-inventory.json), with the same proposal reference;
`trustsc-docs-lint check` fails when the three disagree.

| Entry | Proposal | Upstream state | Introduced by |
|---|---|---|---|
| `Column` | [Compliatory/MedUI#32](https://github.com/Compliatory/MedUI/issues/32) | proposed upstream, in no pinned release | #104 |
| `Grid` | [Compliatory/MedUI#32](https://github.com/Compliatory/MedUI/issues/32) | proposed upstream, in no pinned release | #104 |
| `Overlay` | [Compliatory/MedUI#32](https://github.com/Compliatory/MedUI/issues/32) | proposed upstream, in no pinned release | #104 |
| `TRUSTSC-X001` | TrustSC-DRAFT-DIAG | draft, not filed | #67 |
| `TRUSTSC-X002` | TrustSC-DRAFT-DIAG | draft, not filed | #67 |
| `TRUSTSC-X003` | TrustSC-DRAFT-DIAG | draft, not filed | #67 |
| `TRUSTSC-X004` | TrustSC-DRAFT-DIAG | draft, not filed | #67 |
| `TRUSTSC-X005` | TrustSC-DRAFT-DIAG | draft, not filed | #67 |
| `TRUSTSC-X006` | TrustSC-DRAFT-DIAG | draft, not filed | #67 |
| `TRUSTSC-X007` | TrustSC-DRAFT-DIAG | draft, not filed | #67 |
| `TRUSTSC-X008` | TrustSC-DRAFT-DIAG | draft, not filed | #106 |

`Column`, `Grid` and `Overlay` are the containers of
[ADR-029](../adr/ADR-029-nested-containers-column-grid-overlay.md), each labelled with all its
fields and named values. The compiler solves them into their descendants' rectangles at build time;
`@safety_critical` on one names its `<id>-background`
panel, with `Bounds` only. The pinned contract defines none of
them, so no conformance claim covers a screen that uses one.

`TrustSC-DRAFT-DIAG` is a draft that has not been filed. It would ask the contract either to
register a code for each condition in the local code table above or to leave the condition
implementation-local. [Compliatory/MedUI#33](https://github.com/Compliatory/MedUI/issues/33)
proposes how a consumer declares such a code, not these conditions.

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
