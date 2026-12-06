# Usability Engineering File — TrustSC

> Filled-in example for TrustSC itself. See
> [`software_development_file/templates/IEC_62366/Usability_Engineering_File.md`](../../templates/IEC_62366/Usability_Engineering_File.md)
> for the blank template, and [`docs/iec62366/README.md`](../../../docs/iec62366/README.md) for the
> underlying clause-by-clause guidance.

## Document control

- **Product / software item:** TrustSC's UI layer (`trustsc-ui`, the MedUI DSL, `trustsc-text-*`,
  `adapters/trustsc-vulkan-winit`)
- **Scope note:** TrustSC provides UI *building blocks* and build-time enforcement, not a finished
  device's usability engineering file — a manufacturer's actual use specification, evaluation
  results, and summative testing are theirs to conduct and document. This file states what
  TrustSC's mechanisms can feed into that process.

## 1. Use specification

> `IEC 62366-1:2015 §5.1 Use specification`

Not applicable to TrustSC as an SDK — intended use, patient population, and use environment are
device-specific and belong to the manufacturer's own use specification.

## 2. Frequently used functions and hazard-related use scenarios

> `IEC 62366-1:2015 §5.2 Identify frequently used functions and hazard-related use scenarios`

TrustSC's `@safety_critical` MedUI annotation (see
[`docs/dsl/safety-monitor-contract.md`](../../../docs/dsl/safety-monitor-contract.md) and
[ADR-011](../../../docs/adr/ADR-011-medui-safety-monitor-and-vulkan-viewport-contract.md)) is the
mechanism a manufacturer uses to mark which UI elements correspond to hazard-related use scenarios in
their own analysis. ADR-011 states that a safety-critical UI element should also bind an explicit
`requirement` identifier so its traceability stays compatible with the governance model. The `.medui`
compiler (`crates/trustsc-ui-dsl-authoring`) enforces this for every annotated node: without a
requirement it fails the build (`MEDUI-E070` where the field is otherwise optional,
`MEDUI-E012` where it is always mandatory). Kinds with no `requirement` field (`Label`, `Clock`,
`Image`, `SignalTrace`, `VulkanViewport`) therefore cannot be annotated (`MEDUI-E070`), so such
content cannot be marked as safety-critical. The compiler checks that an identifier is present, not
that it names an existing requirement.

## 3. User interface specification

> `IEC 62366-1:2015 §5.3 User interface specification`

Authored as `.medui` source files (see [`docs/dsl/overview.md`](../../../docs/dsl/overview.md)) —
a deterministic, build-time-only UI description language. `examples/hello_world/hello_world.medui`
is a minimal worked specification; `examples/class_c_monitor` is a fuller one (NeuroSense 500,
1920×1080, 156 lines, 6 golden references).

**Keyboard operation (#197).** Some target devices have a keyboard and others do not: buttons and
text inputs can be operated by keyboard, and nothing depends on a keyboard being present
([ADR-027](../../../docs/adr/ADR-027-bounded-input-and-critical-action.md), amendment on keyboard
operation, Proposed). Specified behaviour:

- Tab and Shift+Tab walk the controls the pointer can reach, in screen declaration order, wrapping.
  Nothing is focused at the start. Escape, a pointer press and window focus loss leave a button.
- Enter, and no other key, activates the focused button, on release. A held Enter acts once (the
  platform's repeat is marked and ignored); Enter with Shift, Control, Alt or Super held at the press
  or at the release activates nothing; moving the focus, a pointer release, or any cause that
  cancels a pointer press, cancels it. In a text input Enter commits the text once, on the way
  down, and activates nothing.
- The focused button has a light and a dark band inside its face, clear of its label.

Hazard-related use scenarios for the manufacturer's evaluation: a critical button activated by an
operator who did not look at where the focus was; a halt that takes several Tab presses to reach; a
text input now further away by Tab. No confirmation step exists. None of this has been evaluated
with users or tried on a physical keyboard. Touch is not implemented.

## 4. User interface evaluation plan

> `IEC 62366-1:2015 §5.4 User interface evaluation plan`

`--verify-ui` ([ADR-016](../../../docs/adr/ADR-016-automated-ui-verification-and-manual-generation.md))
provides automated, repeatable *rendering-correctness* evaluation (does approved content render
within its compiled bounds, on the CI lavapipe rasterizer and real hardware) — this is necessary but
not sufficient usability evidence. It cannot substitute for formative/summative evaluation with
representative users, which remains the manufacturer's responsibility.

## 5. User interface design and implementation

> `IEC 62366-1:2015 §5.5 User interface design and implementation`

Implemented across `trustsc-ui-dsl-authoring` (the `.medui` compiler), `trustsc-ui` (UI policy/runtime
types), and `adapters/trustsc-vulkan-winit` (Vulkan rendering, glyph atlas upload, the winit event
loop).

## 6. Formative evaluation

> `IEC 62366-1:2015 §5.6 Formative evaluation`

Not conducted by TrustSC itself — a manufacturer's iterative usability evaluation activities are
theirs to run and document, using their own `.medui` screens as the artifact under test.

## 7. Summative evaluation

> `IEC 62366-1:2015 §5.7 Summative evaluation`

Not conducted by TrustSC itself, and not automatable by `--verify-ui` (see §4 above) — summative
evaluation for hazard-related use scenarios requires real representative users and is the
manufacturer's responsibility.

## Localization and text-budget policy

Relevant supporting evidence for usability engineering: every `t("key")` reference in a `.medui`
file is checked at compile time against all approved locales' text widths
([ADR-004](../../../docs/adr/ADR-004-unicode-localization-and-fallback-policy.md),
[ADR-010](../../../docs/adr/ADR-010-medui-i18n-and-text-budget-policy.md)) — a translation that
would overflow its allocated bounds in any approved locale fails the build, rather than truncating
or overlapping at runtime in a way that could confuse or mislead an operator.

The demonstrators carry `en-US`, `fr-FR`, `vi-VN` and `ru-RU`. **The `vi-VN` and `ru-RU` wording is
an unreviewed engineering placeholder: no native reader or domain expert has reviewed it and it is
not approved for clinical use.** It exists to exercise glyph coverage, text budgets and rendered
verification. No usability evaluation, formative or summative, covers it.

## Justification records

```json
{
  "justification_id": "JUS-004",
  "standard": "IEC 62366-1",
  "clause_ref": "IEC 62366-1:2015 §5.2 Identify frequently used functions and hazard-related use scenarios",
  "rationale": "The @safety_critical MedUI annotation is the mechanism ADR-011 intends for binding a hazard-related UI element back to the compliance program via its requirement id; the .medui compiler refuses every annotated node that carries no requirement identifier, including a component that has no requirement field.",
  "evidence_refs": [
    "docs/adr/ADR-011-medui-safety-monitor-and-vulkan-viewport-contract.md",
    "docs/dsl/safety-monitor-contract.md"
  ]
}
```
