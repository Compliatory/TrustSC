# Shared MedUI conformance baseline

TrustSC adopts MedUI `v0.3.0-rc.1` at
`9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb`, the revision pinned by MduX. The exact commit in
[`medui-conformance.toml`](../../medui-conformance.toml) controls both CI's checkout and the test
harness. This adoption is tracked by [MduX #335](https://github.com/Compliatory/MduX/issues/335).

## Declared coverage

| Capability | TrustSC gate | Boundary |
|---|---|---|
| Syntax | All five pinned syntax cases, through `parse_medui_bytes` and the production parser | Expectations come from the pinned `case.json` files, including rejection codes, lines and columns. |
| Diagnostic positions | `full` | 1-based line and UTF-8 byte column are checked against every claimed case. Conditions with no source anchor (build options, an edited AST) report neither. |
| Semantics, layout, safety | Unclaimed | Local compilation exists, but the shared harness has no complete adapters for these phases' inputs and normalized observations. Claiming one fails the gate. |
| RENDERED, EVIDENCE | Unclaimed | Native verification checks/reports are not complete implementations of these observation profiles. No profile or pixel-equivalence claim follows from the syntax pass. |

The new pin adds three syntax cases to the two previously checked. Duplicate authored IDs now fail
while parsing, across root components, Rows and their children; the compiled-node check remains
necessary for synthesized panel IDs and caller-edited ASTs. Invalid UTF-8 now produces `MEDUI-E004`
at its source line and byte column, through the public byte parser, file compiler, checker and Studio file endpoints. I/O failures remain
`MEDUI-E003`.

The harness reports executed and unclaimed cases separately: five of the 27 compiler cases execute.
It fails if the checkout is absent in CI, its revision differs from the manifest, a claimed phase
has no adapter or no cases, or an observation disagrees with the corpus. Regression tests also
exercise a deliberately inverted corpus expectation and an unsupported phase claim. CI exposes
this gate as a named step before the broader test suite.

## Machine-readable diagnostics

`trustsc-medui-check --format=json` is the tool that emits the shared `{tool, findings}` envelope
of `schemas/diagnostic.schema.json`. MedUI Studio's HTTP API is not an envelope producer: its
responses embed `diagnostics` arrays whose members follow the envelope's finding shape
(`fixHint`, lowercase `severity`, `0` for an unknown position). Findings about a file carry its
repository-relative path; findings about unsaved, in-memory source carry the placeholder
`<memory>`, so that `file` is never the empty string the schema forbids.

## Known diagnostic gaps at this pin

The diagnostic constants are an implementation subset, not a complete registry. E000/E001/E002
belong to a recipe reader this crate does not provide. E017, E033/E034/E035 and E054 still use
legacy error paths instead of their registered identities; E053 is not implemented here. E070
is a behavioral divergence:
a safety annotation does not require an otherwise optional Button/TextInput requirement, so such
a node can compile when its other checks succeed. The shared safety phase remains unclaimed.
These are local gaps against the newer registry, not missing definitions in MedUI itself.

Duplicate-ID checking uses only each node's final `id:` value, preserving the parser's existing
last-value-wins behavior for repeated fields. Effective declarations are compared in source order,
including a Row whose final ID appears after its children. Overwritten values reserve no names.
Studio distinguishes missing/unreadable files (E003) from invalid UTF-8 (E004) on detail, frame and
proposal endpoints; valid UTF-8 syntax errors retain their original source text and hash for editing.
The gate's disagreement negative loads its source and runs a positive control before catching the
inverted expectation, then checks the exact mismatch message.

## Reproduction and review

Check out the exact MedUI commit above, then run from TrustSC:

```sh
export MEDUI_CONFORMANCE_DIR=/path/to/pinned/MedUI
CI=1 cargo test --locked -p trustsc-ui-dsl-authoring --test shared_conformance -- --nocapture
cargo test --locked -p trustsc-ui-dsl-authoring -p trustsc-medui-check
```

Paired consumer heads and results belong in
[MduX's results table](https://github.com/Compliatory/MduX/blob/develop/docs/roadmap.md#314-per-capability-conformance-results).
A shared pin permits a shared syntax baseline at full position precision; it does not substantiate the
unclaimed phases or profiles. MduX additionally claims the three other phases and both profiles.
Joint maintainer review of the paired results is still required before MduX #335 is signed off.

Impact is potentially safety-relevant: earlier duplicate rejection and distinct encoding diagnostics
improve compiler conformance evidence without changing device rendering. The affected interfaces
are the host parser, file compiler and checker; their syntax and CLI tests supply the evidence.
No baked artifacts or device risk-control implementation changes here, and no certification or
production-readiness claim is made.
