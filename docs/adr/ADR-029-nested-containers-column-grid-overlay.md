# ADR-029: Nested containers, Column, Grid and Overlay as labelled local extensions

## Status

Proposed; [amended 2026-12-05](#amendment-of-2026-12-05-185).

The change that adds this record changes no code. It is delivered by
[#104](https://github.com/Compliatory/TrustSC/issues/104) (syntax),
[#105](https://github.com/Compliatory/TrustSC/issues/105) (solver and paint order),
[#106](https://github.com/Compliatory/TrustSC/issues/106) (overlap and safety rules) and
[#107](https://github.com/Compliatory/TrustSC/issues/107) (evidence, documentation and tools). Until
then `Row` is the only container a screen compiles with.

Delivered so far (2026-12-04, #104): the syntax, the AST, the canonical form (field order `id`,
`width`, `height`, `columns`, `requirement`, `spacing`, `align`, `distribute` or `valign`,
`background`), the nesting rules and the catalogue entries. Layout refuses `Column`, `Grid`,
`Overlay` and a `Row` holding a container with `MEDUI-E016` until #105. The safety rules of §6 are
not implemented yet (#106). The equivalence test of §3 is committed and ignored until #105.

Delivered so far (2026-12-04, #105): the solver (§5), which replaces the `MEDUI-E016` refusal of the
containers; the node order, paint layers and renderer loop of §7; and the equivalence test of §3.
§7 rule 3 (a later background over an earlier node is `MEDUI-E051`) landed here rather than with
#106, because removing the all-panels-first sort is what makes that cover possible. A container
annotated `@safety_critical` is still refused until #106, which also delivers §8.

Delivered so far (2026-12-04, #106): the rules of §6, which replace that refusal; `TRUSTSC-X008`
(§8); and the ground rule of §8, as recorded in the amendment under it. An annotation that no
component follows is now `MEDUI-E010`, and several annotations on one component add up, as in the
reference; before, both were dropped without a diagnostic.

Delivered so far (2026-12-04, #107): the committed screen `examples/container_layout`, with its
screen package, `verification.json`, a pixel test and its CI lines; the component dictionary,
language reference, style guide, Studio and editor grammar. Unlike in the reference's fixture,
`badge-mark` does not overlap `badge-back`: it would fail the `golden_bounds` limit of §8. No
committed screen therefore overlaps two non-panel nodes; paint order under overlap rests on the
tests of #105. A container background holding another background needed version 2 of the
chrome-colour observation profile
([ADR-026](ADR-026-locally-versioned-observation-profiles.md)).

It extends the closed widget set of [ADR-015](ADR-015-widget-organization-principles.md) inside the
build-time boundary of [ADR-008](ADR-008-deterministic-medui-dsl-boundary.md), and amends the paint
order of [ADR-028](ADR-028-governed-draw-list-and-tessellated-primitives.md) §3, which
[ADR-027](ADR-027-bounded-input-and-critical-action.md) §4 requires before any new overlap.

## Context

A screen is one `Vertical` or `Horizontal` list with one level of `Row`. Columns of controls, tiled
readings and anything drawn over something else need `position:` on every node.

Allowing overlap also breaks an assumption. A press is resolved in reverse node order
(ADR-027 §4), but the renderer paints by kind: panels, viewports, images, traces, control faces,
text. The two agree only because the compiler forbids every overlap except a panel under its
content. With an overlay, a dialog's image would be painted *under* the button face it covers while
the press went to the dialog: the operator would see one thing and operate another.

The reference is MduX at commit `83eab2d9e6e5626419f651c582b08140284b519b` (`tools/medui/Parser.cpp`,
`Layout.cpp`, `Goldens.cpp`, `tests/medui/ContainerLayoutTests.cpp`). The component names, fields and
domains below are the ones proposed upstream in
[Compliatory/MedUI#32](https://github.com/Compliatory/MedUI/issues/32). Where an implementation
issue's summary and the reference differ, the reference wins unless this record says otherwise.

## Decision

### 1. Components and fields

| Component | Required | Optional |
|---|---|---|
| `Column` | `id`, `width`, `height` | `spacing`, `background`, `align`, `distribute`, `requirement` |
| `Grid` | `id`, `width`, `height`, `columns` | `spacing`, `background`, `align`, `requirement` |
| `Overlay` | `id`, `width`, `height` | `background`, `align`, `valign`, `requirement` |
| `Row` (unchanged) | `id`, `height` | `spacing`, `background` |

| Field | Domain |
|---|---|
| `align` | `Start`, `Center`, `End`; default `Start` |
| `distribute` | `Start`, `Center`, `End`, `SpaceBetween`; default `Start` |
| `valign` | `Top`, `Center`, `Bottom`; default `Top` |
| `columns` | a positive integer |

`Start` and `End` are logical edges. They will mirror for right-to-left locales later; today they are
left and right. A well-formed identifier outside a set is `MEDUI-E034`; a value of another kind,
including `columns: 0`, is `MEDUI-E033`. A missing required field is `MEDUI-E012`, an unknown field
`MEDUI-E013`, a repeated id anywhere in the tree (synthetic ids included) `MEDUI-E014`.

`Column`, `Grid` and `Overlay` may be empty, as in the reference. `Row` keeps today's rule.

### 2. Nesting

- A container holds leaves and containers. At most **four** containers enclose each other,
  `Row` included and the screen's `layout:` not counted. The fifth is `MEDUI-E010` at its component
  keyword, and the parser does not descend into it.
- A `Row` with a `Row` ancestor at any distance is `MEDUI-E015`.
- A container has no `position:` (it is not one of its fields, so `MEDUI-E013`). Its children may be
  positioned, in absolute surface coordinates, and must lie inside it.
- A `Row` below another container has no `width`: it takes the width its parent offers (the column
  width, the cell width or the overlay width).
- Containers require a `Vertical` screen layout, as `Row` does today, and are refused with the same
  code under `Horizontal`.

### 3. A root `Column` and the screen's `layout:`

The screen keeps its `layout:`; no root container is implied. Under `Vertical { spacing: s;
padding: p; }`, the same children give **the same rectangles** either listed directly or inside one
`Column { width: Fill; height: Fill; spacing: s; }` with default `align` and `distribute`: the
column's box is the padded content box. #104 states the test and #105 makes it pass. Only the
equality of rectangles is claimed: the wrapper adds a nesting level, an id and, with `background:`,
a node, and a screen that does not fit may be refused with `MEDUI-E051` inside the column and
`MEDUI-E052` at top level.

### 4. Diagnostics

No new `MEDUI` code.

| Condition | Code |
|---|---|
| child outside its container, an unsatisfiable axis, a `Fill` with no room | `MEDUI-E051` |
| overlap not allowed by §7 | `MEDUI-E051` |
| top-level node outside the surface | `MEDUI-E052` |
| positioned node with `Fill` | `MEDUI-E054` |

One local diagnostic is added by §8.

### 5. Solver arithmetic

All arithmetic is integer and truncating, and a remainder is left unused at the end. It is done in
`i64` with checked results. The rules are those of the reference's `Layout.cpp`, specified in
[#105](https://github.com/Compliatory/TrustSC/issues/105); that change copies them into this section
as implemented. Containers are solved entirely at build time. No container exists in the compiled
screen: it resolves into its descendants' rectangles and, with `background:`, one synthetic `Panel`.
The device gains no layout code and the package format does not change.

The rules as implemented, `n` being the number of children in the flow (a positioned child keeps its
absolute surface coordinates, counts nowhere, and must lie inside its container):

- **Main axis** of a `Row` or `Column`: refused if `spacing * (n - 1)` exceeds the space, if a fixed
  size is zero or exceeds what is left, or if a `Fill` would receive nothing.
  `Fill = (space - spacing * (n - 1) - fixed) / fill count`.
- **Placement** across a free extent: `End` and `Bottom` give `extent - size`, `Center` gives
  `(extent - size) / 2`, anything else 0.
- **Across the axis**, a child is `Fill` (the whole extent) or fixed, above zero and not larger.
- **`Row`**: children start to end, top-aligned.
- **`Column`**: children top to bottom, placed across by `align`. The free space is
  `height - (sum of heights + spacing * (n - 1))`, or 0 if any child is `Fill`. `distribute` starts
  at 0 (`Start`), `free / 2` (`Center`) or `free` (`End`); `SpaceBetween` adds `free / (n - 1)`
  after each child when `n > 1`.
- **`Grid`**: `rows = ceil(n / columns)`, 1 when `n` is 0;
  `cell width = (width - spacing * (columns - 1)) / columns`, the height likewise with `rows`; a
  cell without area is refused. Children fill cells row by row, placed across the cell by `align`
  and at its top.
- **`Overlay`**: each child is placed in the whole box by `align` and `valign`.

Every such refusal is `MEDUI-E051`. A top-level container wider than the padded surface, or ending
below it, is `MEDUI-E052`.

### 6. Safety annotation on a container

- `requirement:` on a container follows the promotion rule of any component: an annotated container
  with none, or a blank one, is `MEDUI-E070`.
- `@safety_critical` on `Column`, `Grid` or `Overlay` names the synthetic `<id>-background` panel,
  with `Bounds` only. Without `background:` it selects nothing and is `MEDUI-E012`.
- `ColorHash` on a container is refused with the unknown-check code: its children paint other
  colours inside the rectangle, so no tint can be expected. The golden carries no colour token.
- `Row` stays unannotatable.

The container's `requirement` is not carried into the compiled package (`PanelSpec` has only a colour
token), so it is traceable in the source and not in the verification report. Carrying it would change
the package format and needs its own decision.

### 7. Node order, paint order and hit order

**Node order.** Nodes are emitted in document order, depth first, a container's background before its
descendants. One exception is kept from today: the backgrounds of **top-level `Row`s** are listed
before every other node, so that a top-level node positioned before such a row stays visible and
pressable over it. Every existing screen therefore compiles to the same bytes. The present rule that
lists *every* panel first is removed: it would put a dialog's background under the content the
dialog covers.

**Which overlaps are legal.** Two rectangles overlap when they share a pixel under the half-open rule
of ADR-027 §4.

1. Nodes in different child branches of one `Overlay`, at any depth below those branches, may
   overlap.
2. A panel may lie *under* (earlier in node order than) a node it overlaps: a container's background
   under its descendants, and today's positioned node over a row's background.
3. A synthetic background that is *later* in node order than a node it overlaps would hide it and is
   `MEDUI-E051`, unless rule 1 applies or that node is the background of a container enclosing it
   (nested backgrounds). The reference exempts synthetic panels from the overlap check
   entirely; TrustSC is stricter here.
4. Every other overlap is `MEDUI-E051`.

In an `Overlay` later children are painted over earlier ones.

**Paint follows node order wherever nodes overlap.** The passes of ADR-028 stay, and are repeated
per **paint layer**. Each node occupies a range of passes:

| Node | Passes (0 first) |
|---|---|
| `Panel` | 0 underlay |
| `VulkanViewport` | 1 |
| `Image` | 2 |
| `SignalTrace` | 3 |
| `Button`, `CriticalButton`, `TextInput` | 4 chrome to 5 text |
| `Label`, `Clock`, `NumericDisplay`, `StatusIndicator` | 5 text |

A node's layer is the lowest one, at least 0, such that for every earlier node `a` it overlaps:
`layer(b) >= layer(a)` when `a`'s last pass is before `b`'s first pass, or both are panels (the
underlay list is filled in node order); otherwise `layer(b) >= layer(a) + 1`. The renderer draws
layer 0 through all its passes, then layer 1, and so on.

- The layers are a pure function of the compiled node list, computed once at bind by a governed
  function. The package does not store them and the allocation-free frame path does not compute them.
- A screen with no overlap other than a panel under its content has the single layer 0, so existing
  screens are drawn by the same commands.
- A draw-list command is never merged across layers. Draw budgets are unchanged (one command is
  already charged per primitive). The depth buffer must not let a viewport of an earlier layer hide
  one of a later layer.

Hit order stays reverse node order (ADR-027 §4, `resolve_press` unchanged). For any two overlapping
nodes the later one is now both painted on top and hit first. The whole rectangle of a node occludes,
including the transparent parts of a label or image. An `Overlay` itself is not a node: without
`background:`, its uncovered area blocks nothing.

Layering is delivered **with the solver (#105)**, not after it: no revision of `main` may compile an
`Overlay` that the renderer paints in another order than presses are resolved. The same pull request
removes the all-panels-first sort. The expectation in #107 that the renderer needs no change is
superseded.

### 8. A verified node is not covered

> `ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`

A safety-critical value or control hidden by something painted over it is a hazardous situation that
correct hit testing does not remove. The reference has no rule against it. TrustSC adds one, as a
local diagnostic `TRUSTSC-X008` (#106): **a node that has a golden reference is not overlapped, even
partially, by any later node**, background panels included. The one exception is a container's
annotated background, which that container's own descendants paint over by design. In practice the
cover is a later branch of an `Overlay`, or a node outside a container positioned over its background
(§7 rule 2). The rule covers every `@safety_critical` node, and also positioned nodes with their
automatic `Bounds` reference, whose rendered evidence would otherwise be measured on whatever covers
them.

The rule is geometric, so it also refuses a cover whose pixels would be transparent. It does not
speak about run-time content, and there is no run-time show or hide. #106 records the hazard and
this control in the risk management file.

A golden node *over* other content stays legal. Its ground is uniform only if every earlier node
overlapping its rectangle is a panel and the last of them contains the whole rectangle; that panel's
colour is then the ground, and for a nested container it is the nearest painted ancestor. With no
earlier overlapping node the ground is the clear colour. Otherwise (non-panel content beneath, or a
last panel covering only part of the rectangle) a check that assumes a uniform ground proves nothing
and must not be claimed; #106 and #107 decide how that is reported.

Amendment (#106), how a node without a uniform ground is reported:

- `trustsc_ui_verify::uniform_ground` is the one definition. It also refuses a ground to a node that
  any *later* node overlaps (a branch of an `Overlay` over a node without a golden reference, or an
  annotated background under its own content): the pixels measured would be the cover's.
- The three ground-based checks of ADR-026 §7 are neither owed nor emitted for such a node, and
  `--verify-ui` names each one that has a golden reference.
- `golden_bounds`, `ink_containment`, `text_presence` and `text_contrast` also tell ink from an
  assumed ground. They still run and still fail the run, but where they do not fail the committed
  finding is `not_claimed`, not `held`. The per-run `report.json` keeps their raw outcome.
- `chrome_color` and `color_hash` assume no ground and are unchanged.

The background of an annotated container with content therefore has a `Bounds` golden reference
whose rendered finding is `not_claimed`: the annotation protects the rectangle from covers at build
time, and no pixel check of this engine proves its extent.

Known limit, unchanged by #106: `golden_bounds` searches 8 pixels around a golden rectangle
(ADR-026 §3) and counts a neighbour's ink there as the node's own. An annotated container, whose
neighbours usually sit close to it, can therefore fail `--verify-ui` for a valid layout. It fails
towards refusal; the author needs clearance around it. Attributing pixels to neighbours would be a
new version of the predicate.

### 9. Contract status

`Column`, `Grid`, `Overlay` and `TRUSTSC-X008` are local extensions, labelled as
[ADR-025](ADR-025-component-admission-criteria.md#local-extensions) requires: the three components
with the upstream record `Compliatory/MedUI#32`, the diagnostic with a draft identifier until it is
filed upstream. No conformance claim covers them until a pinned release defines them. The labels and
inventory entries (`provisional`, `local-extension`) land with the change that first makes the
compiler accept each name (#104, #106), because `trustsc-docs-lint` compares the inventory with the
compiler's catalogue; they cannot wait for #107.

> **Note, 2026-12-06.** The MedUI 0.4.0 candidate (`0872dfa`, MEDUI-DEC-011) defines `Column`,
> `Grid` and `Overlay`, with their fields and named values, so they are no longer local extensions:
> the labels, the inventory proposal and the manifest comment lines were removed when the pin moved
> (#237). `TRUSTSC-X008` remains a local extension, declared with `MEDUI-DEC-011` (#245); the contract registers `MEDUI-E072` for the
> covering condition, which TrustSC does not report yet (#240). The corpus pins some container
> outcomes differently from this ADR (the position of an overflow, a covered node, a background id
> collision); each such case is listed with its owning issue in
> [the conformance baseline](../dsl/conformance.md#known-outcomes-at-the-040-candidate). Nothing in
> sections 1 to 8 was changed.

### 10. Left out

Run-time layout, scrolling, percentage sizes, per-child alignment overrides, `valign` on a `Grid`,
z-order fields, and run-time visibility of an `Overlay` child.

```json
{
  "justification_id": "JUS-016",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.3 Software architectural design",
  "rationale": "Containers are resolved wholly at build time, and the one new run-time obligation, painting overlapping nodes in the order presses are resolved, is stated as a function of the compiled node list. The interface between compiler, renderer and input resolution can then be verified without adding layout code to the device.",
  "evidence_refs": [
    "docs/adr/ADR-029-nested-containers-column-grid-overlay.md",
    "crates/trustsc-ui-dsl-authoring/src/layout.rs",
    "adapters/trustsc-vulkan-winit/src/renderer.rs",
    "crates/trustsc/src/input.rs"
  ]
}
```

## Amendment of 2026-12-05 (#185)

This record stays Proposed.

### Every `CriticalButton` is protected from covering

§8 protects only nodes with a golden reference. A `CriticalButton` that is neither annotated nor
positioned can therefore be covered, for example by an `Image` declared after it in an `Overlay`: the
screen compiles with no diagnostic, the press resolves to the cover, and a `TriggerHalt` control is
never requested.

**Decided:** §8's rule (`TRUSTSC-X008`: no later node overlaps it, even partially) is extended to
**every `CriticalButton`**, annotated or not. Not implemented by the change that recorded the
decision.

Delivered (2026-12-05, [#196](https://github.com/Compliatory/TrustSC/issues/196)): the compiler
refuses the cover described above. The rule is the one of §8, applied to one more set of nodes: for
any `CriticalButton` and any later node in node order (§7) sharing a pixel with it, the screen does
not compile, whatever the later node is and wherever it is declared (an `Overlay` branch, a nested
container, a background). A cover that §7 already refuses keeps its `MEDUI-E051`. A node *earlier*
than the button is painted under it by the layers of §7 and stays legal, as do abutting rectangles.
A container's annotated background may still lie under its own content, and exempts nothing that
covers a button inside it. This refuses screens that earlier compiled, whether or not the covering
pixels would be transparent.

The rule does not extend to `Button`, `TextInput` or other nodes without a golden reference, and it
is a rule of the compiler: a hand-built screen package is not checked for it.

### The known limit of §8 is wider than stated

`golden_bounds` also fails a control of an ordinary `Row`, not only an annotated container, when an
abutting node's ink lies in its search window
([#189](https://github.com/Compliatory/TrustSC/issues/189)).

Addressed (2026-12-05, [#189](https://github.com/Compliatory/TrustSC/issues/189)):
`trustsc.local/ink-in-bounds` version 2 no longer counts pixels outside the golden rectangle that
lie inside another non-`Panel` node. The known limit of §8, and the clearance it asked of an author,
no longer apply to a neighbour's ink inside the neighbour's rectangle. What version 2 no longer sees
is recorded in [ADR-026](ADR-026-locally-versioned-observation-profiles.md). The fixture of §9's
delivery note keeps `badge-mark` clear of `badge-back`.

### The rest

The review judges the rest of the record acceptable as written: a container's `requirement` is
traceable in the source only and not in verification reports (§6), and the rules stricter than the
reference stay (§7 rule 3, §8). No committed screen overlaps two non-panel nodes, so layered painting
rests on tests.

## Alternatives considered

- **Keep paint by kind and refuse overlaps the passes would misorder.** It forbids the main use of an
  `Overlay`, a dialog or badge over controls and text.
- **Draw strictly node by node.** Correct, but it changes the commands of every existing screen and
  switches pipelines per node. Layers give the same result where it can be seen.
- **Store a layer in the package.** A second source of truth beside node order, and a format change.
- **Keep every panel first.** A later background would be painted under the content it should cover.
- **Pure document order, as the reference.** It would silently hide a top-level node positioned
  before a backgrounded row, and change existing packages.
- **A new `MEDUI` code for the depth bound.** The contract is not TrustSC's to extend.

## Consequences

- Screens can be composed without hand-placed coordinates, with no new device-side layout.
- The renderer gains a loop over layers, and every pass must be able to draw one layer's nodes.
- Overlap in an `Overlay` can still hide ordinary content that has no golden reference; that is the
  author's declared intent and is not checked.
- TrustSC refuses some sources the reference accepts (§7 rule 3, §8).
