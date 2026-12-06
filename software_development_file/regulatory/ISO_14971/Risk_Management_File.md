# Risk Management File — TrustSC

> Filled-in example for TrustSC itself. See
> [`software_development_file/templates/ISO_14971/Risk_Management_File.md`](../../templates/ISO_14971/Risk_Management_File.md)
> for the blank template, [`docs/iso14971/README.md`](../../../docs/iso14971/README.md) for the
> underlying clause-by-clause guidance, and
> [`docs/iec62304/06-risk-management-process.md`](../../../docs/iec62304/06-risk-management-process.md)
> for the software-specific slice of this process.

## Document control

- **Product / software item:** TrustSC
- **Scope note:** this file documents how TrustSC's `trustsc-governance` types and design mechanisms
  support a manufacturer's own ISO 14971 risk management file for a device built on it — it is not a
  risk management file for a specific finished device, since TrustSC has no clinical intended use
  of its own.

## 1. Risk management plan summary

> `ISO 14971:2019 §4 General requirements for risk management system`

`trustsc_core::DeviceContext.safety_class` (`Class B`/`Class C`) is the top-level classification driving
how much of `trustsc-governance`'s enforcement applies: a `Class C` device's `ComplianceProgram` must
record at least one `Hazard`, per `ComplianceProgram::validate()`.

## 2. Risk analysis

> `ISO 14971:2019 §5 Risk analysis`

`trustsc_governance::Hazard { id, description, controlled_by }` records the outcome of a manufacturer's
hazard analysis — `Hazard::validate()` rejects a hazard with an empty `controlled_by` list, so a
hazard cannot be recorded without at least one requirement addressing it. `examples/class_c_monitor`
(NeuroSense 500) is a worked example: a delayed or missed sedation-index alert is treated as a
hazardous-contribution scenario, controlled by requirements around `Classifier1D::predict()`'s
deterministic, allocation-free inference latency and the fail-closed self-test at startup
([ADR-017](../../../docs/adr/ADR-017-zero-soup-ml-inference-pipeline.md)).

### Hazardous situation: a classification is computed from corrupted weights

- **Situation:** the model package a classifier is built from is not the content that was baked (a
  flipped bit in storage or during loading, a partial update), or is intact but is not the model
  that was approved, and a wrong state or index is shown without any sign of it.
- **Risk control:** both classifier constructors recompute the package's content digest and refuse a
  difference from the recorded one, or from the digest the application states as approved, before
  any inference, then re-run the golden vectors (ADR-017, amendments of #169 and #182).
- **Verification:** `tools/trustsc-alloc-check/tests/static_model.rs`, every weight and bias bit of
  `eeg-demo` flipped in turn, on both paths, and a resealed package refused as not approved.
- **Remaining, not controlled in software:** corruption after construction (there is no periodic
  check), of the code, the scratch buffers or the inputs; the approved digest changed together with
  the package; an application deriving the approval from the loaded package; a wrong model approved
  as intended. Checking that the approval is written from the reviewed model, memory protection or
  error correction, authentication of the software image and any periodic re-construction of the
  classifier are the device manufacturer's. So are severity, probability and acceptability. See
  `ISO 14971:2019 §7.3 Implementation of risk control measures`.

### Hazardous situation: text drawn against a budget it was not checked for

- **Situation:** a screen is joined at run time to a text, font or image package other than the one
  its bounds were checked against (for instance a re-baked package with a longer translation), so
  content is drawn outside its allocated area, over other information or truncated.
- **Risk control:** the compiled screen records the packages by locale, id and content digest, and
  every bind recomputes the digest and refuses a difference with `PackageNotApproved`
  ([ADR-010](../../../docs/adr/ADR-010-medui-i18n-and-text-budget-policy.md)).
- **Verification:** `examples/class_c_monitor/tests/package_approval.rs`,
  `tools/trustsc-alloc-check`, and the screen verify step in CI.
- **Remaining:** a no-allocator application must make the check itself; the check does not cover
  content echoed at run time, which the glyph-set and capacity bounds address. Severity,
  probability and acceptability are the device manufacturer's to estimate.

### Hazardous situations: drawing through the governed draw list

[ADR-028](../../../docs/adr/ADR-028-governed-draw-list-and-tessellated-primitives.md) (Accepted) §10
registers them: part of a screen dropped by a draw budget overflow (HAZ-DRAW-001), a vertex that
differs between targets (HAZ-DRAW-002), a clip that fails open (HAZ-DRAW-003) and an aliased thin
stroke that is hard to read (HAZ-DRAW-004). The renderer draws panels and interactive chrome from
the list; text, images, the signal trace and the waterfall are outside these controls.

For HAZ-DRAW-001, `crates/trustsc-draw` records a primitive whole or not at all, the adapter refuses
at bind a screen whose worst case does not fit, and a refused primitive or upload fails the frame
before anything is submitted. For HAZ-DRAW-002 the curved and slanted primitives are computed with
the crate's own arithmetic, their vertex bits are pinned by tests run in debug and release on the CI
host, and pixel tests compare what the adapter draws with the ideal shapes on a software rasteriser;
no other target is exercised. For HAZ-DRAW-003 the list's clip only narrows, a refused clip leaves
the one in force, and the adapter gives each command its own scissor, empty for a clip outside the
surface. It cannot stop a caller that ignores the refusal from drawing under the previous clip.
HAZ-DRAW-004 is open.

Verification: `crates/trustsc-draw/tests/`, `crates/trustsc/src/draw_budget.rs`,
`adapters/trustsc-vulkan-winit/src/draw_list.rs` and
`adapters/trustsc-vulkan-winit/src/primitive_pixel_tests.rs`. See
`ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`.

### Hazardous situation: an operator sees one control and operates another

Where screen content overlaps (an `Overlay`), painting by pass could show a control on top of what
a press resolves to. The control is
[ADR-029](../../../docs/adr/ADR-029-nested-containers-column-grid-overlay.md) §7 (Proposed): paint
layers computed from the compiled node order, and the compiler's refusal of a background painted
over an earlier node. Verification: `crates/trustsc/src/paint_layers.rs`, the offscreen paint-layer
tests in `adapters/trustsc-vulkan-winit/src/renderer.rs` and
`crates/trustsc-ui-dsl-authoring/tests/container_layout.rs`.
Residual: a press is blocked by a node's whole rectangle, so a control that stays visible through
the unpainted parts of a later label or image does not respond. It fails towards no action and is
the author's declared overlap; the compiler does not detect it.
See `ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`.

### Hazardous situation: safety-relevant content is hidden behind other content

An `Overlay`, or a node positioned over a container's background, could paint over a
safety-critical value or control, which correct hit testing does not reveal to the operator. The
control is [ADR-029](../../../docs/adr/ADR-029-nested-containers-column-grid-overlay.md) §8
(Proposed): the compiler refuses (`TRUSTSC-X008`) any later node over one that has a golden
reference, even partially; it also refuses an annotation it could not carry out (an annotated
container without a background, an annotation no component follows). Verification:
`crates/trustsc-ui-dsl-authoring/tests/container_safety.rs`.
The compiler likewise refuses any later node over a `CriticalButton`, annotated or not (ADR-029,
amendment of 2026-12-05, #196), so that no later node of a compiled screen can hide a halt control
or take its presses.
Residual: only `CriticalButton`s and nodes with a golden reference (annotated or positioned) are
protected. Other content, `Button` and `TextInput` controls included, may be covered inside an
`Overlay`, including content inside an annotated container, whose own content is exempt from the
rule. A screen package built by hand, not by the compiler, is not checked. The check is geometric,
on the compiled rectangles, and does not speak of run-time content that leaves its rectangle. Where
a node has content under or over it, pixel checks are reported
`not_claimed`, and an annotated container background with content has no rendered proof of its
extent. See `ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`.

Since #188 every annotated node carries a requirement identifier: the compiler refuses
`@safety_critical` on a `Label`, `Clock`, `Image`, `SignalTrace` or `VulkanViewport`
(`MEDUI-E070`). Such content cannot be marked safety-critical and has no `ColorHash` or tint check;
when positioned it keeps a `Bounds` reference, which places it under the cover rule above, and an
unpositioned one is not protected. In the NeuroSense 500 example the patient identifier caption lost
its tint and digest checks; its position, presence, containment and contrast checks remain. Whether
static safety-relevant wording needs a rendered colour proof is for the manufacturer to decide.

### Hazardous situation: a requested halt is not carried out, or cannot be requested

A halt that an operator needs is not executed, executed late or in part, or its failure goes
unnoticed; or the control cannot be operated. TrustSC resolves and traces a critical action and
executes nothing
([ADR-027](../../../docs/adr/ADR-027-bounded-input-and-critical-action.md) §8 and its amendment of
2026-12-05, Proposed). The integrating manufacturer has to define and verify: what a halt means for
the device; which software executes it; how its execution and failure are audited and persisted; how
quickly it must happen; and what an orderly stop is. The startup refusal of a `TriggerHalt` screen
without an input closure does not show that the closure acts on it. Controls can be operated by
pointer and, where the device has one, by keyboard
([ADR-027](../../../docs/adr/ADR-027-bounded-input-and-critical-action.md), amendment on keyboard
operation). Touch events are not handled, and a window of another aspect ratio refuses all pointer
input with a message on stderr only: on a device without a keyboard no control can then be
operated, and this is not controlled in software. A device has to
provide the means to halt and a fixed window geometry, or another control. Severity, probability and
acceptability are the manufacturer's to estimate. See
`ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`.

### Hazardous situation: a control is activated by keyboard without being intended

An operator presses Enter while the focus is on a button they did not mean to operate, a critical
one included. Controls in software (ADR-027, amendment on keyboard operation): nothing is focused at
the start; one activation key, which types nothing; activation on release; a held key acts once and
never follows a focus change; an Enter with a modifier held at the press or the release activates
nothing (the rules of MEDUI-PROFILE-KEYBOARD, run against 32 shared vectors, no profile claimed);
every cause that cancels a pointer press, and any pointer release, cancels a key press; a ring
shows the focused button, and the renderer refuses a screen where it cannot be drawn clear of the
label. Residual: there is no confirmation step, a critical button can be the first control Tab
reaches, and a `CriticalButton` has no pressed appearance. The audit trail does not say whether a
key or the pointer activated. Severity, probability and acceptability are the manufacturer's to
estimate. See `ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`.

### Hazardous situation: unreviewed wording is read by an operator

The text packages carry `vi-VN` and `ru-RU` strings that **no native reader or domain expert has
reviewed; they are engineering placeholders and are not approved for clinical use**. A wrong or
ambiguous translation of a state or a control label could lead to a wrong action. The automated
checks cannot detect this: they establish coverage, fit and rendering, not meaning. Nothing on the
device refuses these locales, so the risk is **not controlled in software**. The only control is
information for safety (this file, the recipe, ADR-004, the manual's introduction): a manufacturer
must have the wording reviewed, replaced or removed before clinical use.

### Hazardous situations: text in scripts that need shaping

Identified before any of that support exists
([ADR-030](../../../docs/adr/ADR-030-script-support-and-locale-approval.md), accepted as direction only; identifiers
shared with the sibling MduX). No severity, probability or acceptability is estimated: those are the
device manufacturer's. See
`ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`.

| Hazard | Situation | Possible consequence | Proposed control (not implemented) |
|---|---|---|---|
| HAZ-SCRIPT-001 | A wrong glyph form: joining form, ligature or conjunct | A clinical word reads as another word or cannot be read | Fixture corpus reviewed by a native reader; unlisted features not applied |
| HAZ-SCRIPT-002 | A mark is missing or misplaced | A word changes meaning | Tests per mark feature; rendered check of stacked-mark containment |
| HAZ-SCRIPT-004 | Bidirectional resolution reorders a number, sign, range or unit | A value is misread or attached to the wrong unit | Values and units isolated as left-to-right runs; fixtures in right-to-left context |
| HAZ-SCRIPT-007 | A fallback font substitutes silently | Text is illegible or in a form the reader does not accept | Fallback resolved at bake time, the supplying font recorded and pinned by digest |

Use errors that follow from these belong to the manufacturer's analysis under
`IEC 62366-1:2015 §5.2 Identify frequently used functions and hazard-related use scenarios`, the
design measures against them to `IEC 62366-1:2015 §5.5 User interface design and implementation`.

Present controls are partial: the baker refuses combining marks, non-NFC text, a declared
right-to-left direction and code points outside a declared charset or absent from the font. A recipe
with no charset can still bake some scripts that identity shaping draws wrong (ADR-030, decision 7).

## 3. Risk evaluation

> `ISO 14971:2019 §6 Risk evaluation`

Not automated by `trustsc-governance` — deciding whether an estimated risk is acceptable as-is is the
manufacturer's clinical/regulatory judgment. `trustsc-governance` records the *outcome* of that judgment
(which hazards have controls) but does not perform the evaluation itself.

## 4. Risk control

> `ISO 14971:2019 §7 Risk control`

Every risk control measure is required to exist as an actual `Requirement`
(`crates/trustsc-governance/src/lib.rs`), not a free-floating note — `Hazard.controlled_by` is a list of
`RequirementId`s. Each such `Requirement` must in turn have at least one `VerificationCase`
(`ComplianceProgram::validate()`), so a risk control measure cannot be recorded as implemented
without also being verified.

## 5. Overall residual risk evaluation

> `ISO 14971:2019 §8 Evaluation of overall residual risk`

Not automated — `ComplianceProgram::release_evidence_summary()` gives a release-time snapshot
(`hazards=`, `verifications=` counts) useful as an input to this judgment, but the judgment itself —
whether overall residual risk is acceptable — remains the manufacturer's.

## 6. Risk management review

> `ISO 14971:2019 §9 Risk management review`

The `trustsc_governance::AuditEvent` trail (`Lifecycle`/`Verification` categories, sequenced) gives a
reviewer a chronological record of when each hazard, requirement, and verification was added,
usable as supporting evidence that the plan in §1 was actually executed in the order claimed.

`Runtime` events, critical activations among them, are in the same trail. It lives in memory and is
bounded, with loss counted and reported
([ADR-031](../../../docs/adr/ADR-031-audit-trail-ownership-and-bounds.md)). It is a record of the
device only if the integrator registers an audit sink and persists what it receives: durability,
integrity, retention and timestamps are the integrator's, and TrustSC claims no control for them.

## 7. Production and post-production activities

> `ISO 14971:2019 §10 Production and post-production activities`

`trustsc_governance::ProblemReport { id, summary, closed }` is where field information (via a
manufacturer's own complaint/incident intake) would be recorded once triaged into TrustSC's
governance model — this project provides the record type, not the intake process itself; see
[`docs/iec62304/08-problem-resolution-process.md`](../../../docs/iec62304/08-problem-resolution-process.md).

## Justification records

```json
{
  "justification_id": "JUS-009",
  "standard": "ISO 14971",
  "clause_ref": "ISO 14971:2019 §7.3 Implementation of risk control measures",
  "rationale": "Binding a compiled screen only to the packages its text budgets were checked against is the implemented control for text drawn against a budget it was not checked for, and the listed tests verify that a changed package is refused.",
  "evidence_refs": [
    "crates/trustsc-text-static/src/approval.rs",
    "crates/trustsc/src/screen_text.rs",
    "examples/class_c_monitor/tests/package_approval.rs"
  ]
}
```

```json
{
  "justification_id": "JUS-018",
  "standard": "ISO 14971",
  "clause_ref": "ISO 14971:2019 §7.3 Implementation of risk control measures",
  "rationale": "Recomputing the model content digest at classifier construction and comparing it with the recorded and the application-approved values is the implemented control for a package corrupted before it is loaded or substituted, verified by flipping every weight bit of the demonstrator model and by a resealed package; it does not control corruption after loading or a change of the approval together with the package.",
  "evidence_refs": [
    "crates/trustsc-ml-static/src/digest.rs",
    "docs/adr/ADR-017-zero-soup-ml-inference-pipeline.md",
    "tools/trustsc-alloc-check/tests/static_model.rs"
  ]
}
```

```json
{
  "justification_id": "JUS-007",
  "standard": "ISO 14971",
  "clause_ref": "ISO 14971:2019 §7.1 Risk reduction",
  "rationale": "Hazard.controlled_by requires at least one Requirement, and that Requirement in turn requires at least one VerificationCase (ComplianceProgram::validate()), so a risk control measure cannot be recorded as in place without also being tied to verification evidence.",
  "evidence_refs": [
    "crates/trustsc-governance/src/lib.rs",
    "docs/adr/ADR-017-zero-soup-ml-inference-pipeline.md",
    "examples/class_c_monitor"
  ]
}
```

```json
{
  "justification_id": "JUS-017",
  "standard": "ISO 14971",
  "clause_ref": "ISO 14971:2019 §5.4 Identification of hazards and hazardous situations",
  "rationale": "The hazardous situations that shaping, bidirectional text and font fallback can introduce are identified before any of them is implemented, so that their controls are conditions of approving a locale. Those controls are not implemented.",
  "evidence_refs": [
    "docs/adr/ADR-030-script-support-and-locale-approval.md",
    "tools/trustsc-font-baker/src/lib.rs"
  ]
}
```

```json
{
  "justification_id": "JUS-015",
  "standard": "ISO 14971",
  "clause_ref": "ISO 14971:2019 §5.4 Identification of hazards and hazardous situations",
  "rationale": "The hazardous situations a governed draw list can introduce are identified in the record that decides its design, before implementation, so that their controls are requirements of the delivering changes. None of those controls is implemented yet.",
  "evidence_refs": [
    "docs/adr/ADR-028-governed-draw-list-and-tessellated-primitives.md"
  ]
}
```
