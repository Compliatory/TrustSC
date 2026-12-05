# MedUI DSL component dictionary

The pinned MedUI specification (`spec/component-model.md`, at the commit in
[`medui-conformance.toml`](../../medui-conformance.toml)) is the authority for component names,
fields and closed named values. The `compiler_tables_match_the_pinned_specification` test in
`crates/trustsc-ui-dsl-authoring/tests/shared_conformance.rs` keeps the compiler and that
specification in step; this page explains, and does not define.

What each component guarantees, and what it still owes against the twelve admission criteria of
[ADR-025](../adr/ADR-025-component-admission-criteria.md), is recorded in
[`component-inventory.json`](component-inventory.json). A component in this dictionary is not
necessarily admitted: read its status there.

## `CriticalButton`

Required properties:

- `id`
- `requirement`
- `width`
- `height`
- `label`
- `color`
- `on_press`

Notes:

- `requirement` is a TrustSC traceability extension used to keep the generated UI aligned with the existing governance path.
- `label` must be `t("key")`.
- `color` is the face; the label takes its approved pair, as for [`Button`](#button).
- `on_press` accepts the closed named values `NoOp` and `TriggerHalt`.
- No later node may cover it, even partially, annotated or not (`TRUSTSC-X008`, a local extension,
  ADR-029 §8): a later `Overlay` branch or background over it does not compile.
- Both reach the application as `CriticalAction` with a trace; the toolkit executes neither, and a
  screen declaring `TriggerHalt` needs an input closure to start
  ([safety-monitor contract](safety-monitor-contract.md#critical-actions-the-toolkit-traces-the-host-executes)).

## `VulkanViewport`

Required properties:

- `id`
- `width`
- `height`
- `stream_source`

Notes:

- the generated package reserves a region for direct imaging output
- it does not embed arbitrary render logic in the UI layer
- `@safety_critical` is refused (`MEDUI-E070`): the component takes no `requirement`

## `SignalTrace`

A scrolling 2D amplitude trace (ADR-018) — a single-channel signal such as an EEG/ECG waveform.
Distinct from `VulkanViewport`'s 3D spectral heightfield: this renders one scrolling line, not a
waterfall mesh.

Required properties:

- `id`
- `width`
- `height`
- `stream_source`
- `color` (theme token)

Notes:

- the generated package reserves a region only; live samples arrive each frame through
  `FrameInputs::push_sample` (a single scrolling ring, distinct from `VulkanViewport`'s
  `push_row` `rows × bins` ring)
- renders via the flat solid-color pipeline with `LINE_STRIP` topology — no dedicated GLSL, no
  new committed `.spv`
- carries no requirement and no approved text key (live data, not approved static content)
- `@safety_critical` is refused (`MEDUI-E070`): the component takes no `requirement`

## `Row`

A compile-time-only horizontal container, nested exactly one level inside a `Vertical` screen
layout. It disappears from the compiled package: its children are emitted as flat nodes with
absolute bounds (ADR-008 intact).

Required properties: `id`, `height`. Optional: `spacing` (defaults to `0px`), `background`
(a theme color token — emits a synthetic `Panel` node with id `{row_id}-background` spanning
the content width beneath the row's children, listed before every other compiled node; Panels carry no requirement or text and are
exempt from the overlap rule).

Notes:

- children are regular leaf components, one property per line; nesting another `Row` is rejected
- `@safety_critical` cannot annotate a `Row` itself (annotate its children)
- children with `height: Fill` take the Row's height; a child taller than the Row is rejected

## `Column` (local extension)

A compile-time container that places its children top to bottom. It is not part of the pinned MedUI
contract: see [Local extensions](conformance.md#local-extensions) and
[ADR-029](../adr/ADR-029-nested-containers-column-grid-overlay.md).

Required properties: `id`, `width`, `height`. Optional: `spacing` (defaults to `0px`), `background`
(theme color token), `align` (`Start` (default), `Center`, `End`: placement across the column),
`distribute` (`Start` (default), `Center`, `End`, `SpaceBetween`: placement of the free height),
`requirement`.

## `Grid` (local extension)

A compile-time container of equal cells, filled row by row. Local extension, ADR-029.

Required properties: `id`, `width`, `height`, `columns` (a positive integer). Optional: `spacing`,
`background`, `align` (`Start` (default), `Center`, `End`: placement across the cell; children sit
at the top of their cell), `requirement`. The number of rows follows from the number of children.

## `Overlay` (local extension)

A compile-time container whose children are each placed in its whole box and may overlap one
another; later children are painted over earlier ones and take the press first. Local extension,
ADR-029.

Required properties: `id`, `width`, `height`. Optional: `background`, `align` (`Start` (default),
`Center`, `End`), `valign` (`Top` (default), `Center`, `Bottom`), `requirement`.

Notes common to the three:

- like `Row`, they disappear from the compiled package; `background` emits one `Panel` node named
  `{id}-background`
- a container takes no `position`; its children may be positioned, inside it
- `Start` and `End` are logical edges; today they are left and right
- `@safety_critical` on one of them names its background panel, with `Bounds` only, and therefore
  needs `background`
- a node with a golden reference, and every `CriticalButton`, may not be covered by a later node,
  even partially (`TRUSTSC-X008`)
- `golden_bounds` does not attribute ink inside an adjacent non-`Panel` node, so it cannot see a
  positioned or annotated node spilling into one (ADR-026, amendment for #189)

## `Label`

Static approved text with no interaction and no requirement (titles, units).

Required properties: `id`, `width`, `height`, `text` (`t("key")`), `color`.

Notes:

- budgeted at compile time against **every** approved locale of the key, like button labels
- `@safety_critical` is refused (`MEDUI-E070`): the component takes no `requirement`

## `Clock`

Wall-clock date/time fed by the platform adapter — applications write zero code for it.

Required properties: `id`, `width`, `height`, `format` (`TimeSeconds` | `DateTimeSeconds`).

Notes:

- renders from the standard package's `SET-ASCII-DIGITS` glyph set (digits, `-`, `:`, space)
- budgeted at compile time against its fixed glyph sequence (`HH:MM:SS`, or
  `YYYY-MM-DD HH:MM:SS` for `DateTimeSeconds`)
- carries no requirement and no approved text key (dynamic, platform-fed content)
- `@safety_critical` is refused (`MEDUI-E070`): the component takes no `requirement`

## `NumericDisplay`

A live numeric value bound to an approved `NumericTemplate` and a named realtime data source.
Requirement-bearing; eligible for `@safety_critical`.

Required properties: `id`, `width`, `height`, `requirement`, `template` (quoted template id in
the **display** package), `source` (quoted realtime source name), `color`.

Notes:

- budgeted at compile time as `max_chars ×` the widest digit advance of the template's glyph
  set, plus any affix runs — the compiler therefore requires the display text package
- the golden reference emitted by `@safety_critical` pins bounds and color; the digits vary at
  runtime by design (`text_key: None`)

## `StatusIndicator`

An enumerated device-state display; the application selects the active state by index at runtime.
Requirement-bearing; eligible for `@safety_critical`.

Required properties: `id`, `width`, `height`, `requirement`, `source`,
`states` (`[t("KEY-A"), t("KEY-B"), …]`). Optional: `colors` (`[token, …]`, same length as
`states`; defaults to the neutral status token for every state).

Notes:

- **every** state label in **every** approved locale must fit the node's bounds — the widest
  translation of the widest state defines the compile-time budget

## `Image`

A governed raster image (ADR-014): the `img("IMAGE-ID")` reference must name a baked image
package (`generated/images/`), and the declared `width`/`height` must equal the package's
intrinsic dimensions **exactly** — images render at intrinsic size only, there is no runtime
scaling.

Required properties: `id`, `width`, `height`, `source: img("IMAGE-ID")`.

Notes:

- `@safety_critical` is refused (`MEDUI-E070`): the component takes no `requirement`
- typically combined with `position:` (e.g. a brand mark pinned to the top bar)

## `Button`

The application-semantic interactive button (ADR-015). A press is delivered to the application
as a `ButtonPressed { source }` event through the bounded outbound event plane — by data, not by
callback. What a press *means* belongs to the application; framework-governed system events
belong to `CriticalButton`, so declaring `on_press` on a `Button` is a compile error.

A button, critical or not, is operated by pointer or keyboard: Tab and Shift+Tab move the focus
through buttons and text inputs in declaration order, Enter activates on release
([ADR-027](../adr/ADR-027-bounded-input-and-critical-action.md), amendment on keyboard operation).
Leave at least 4 pixels between the label and the top and bottom edges, or the left and right ones,
in every locale, or the renderer refuses the screen: it could not show the focus.

Required properties: `id`, `width`, `height`, `label` (`t("key")`), `color`,
`source` (quoted event key, e.g. `"ACK_BUTTON"`). Optional: `requirement` (traced when present).

Notes:

- the label is static approved text, budgeted at compile time against **every** approved locale
- the face and pressed tints are derived from the `color` token at binding time, never per frame
- the label colour is not declared: it is the approved pair of the face, for `Button` and
  `CriticalButton` alike. `TopbarBackground` and `PrimaryAction` carry the near-white overlay colour;
  every other face carries the `TopbarBackground` colour. A pressed face is the resting one darkened
  (to 80 % under a light label, 85 % under a dark one). This is a TrustSC rendering choice, not part
  of the shared contract
- eligible for `@safety_critical`; its golden reference pins label key, color and bounds

## `TextInput`

An operator-editable text field (ADR-015): a **controlled component** — the application owns the
buffer, applies the editing events it drains each frame, and echoes the result back through
`FrameInputs::set_text`; the renderer stores nothing. Content is restricted to a baked, approved
charset and a declared maximum length.

Required properties: `id`, `width`, `height`, `source` (quoted echo/event key), `max_length`
(positive integer, a character count), `color`. Optional: `charset` (named approved charset;
defaults to `AsciiText` → the standard package's printable-ASCII `SET-ASCII-TEXT` glyph set),
`requirement` (traced when present).

Notes:

- budgeted at compile time as `max_length ×` the widest glyph advance of the declared charset —
  an over-budget `max_length` **fails the compile**, mirroring the `NumericDisplay` fit check
- `on_press` is rejected, like on `Button`
- the golden reference pins bounds and color; the typed content varies at runtime by design
  (`text_key: None`, the `NumericDisplay` precedent)
- both bounds are enforced at runtime (ADR-027 §6): the font repertoire, then the node's charset.
  Typing, editing and `set_text` refuse anything outside them, or beyond `max_length`, whole and
  with a typed reason; nothing is truncated or filtered
- editing positions are Unicode scalar indices; there is no IME composition, selection, clipboard
  or paste, and no key-repeat policy

## Precise positioning (`position:`, any leaf component)

Any leaf component may declare `position: <X>px, <Y>px;` — the **absolute screen coordinates**
of its top-left corner (ADR-014). A positioned component is out of flow: `Fill` siblings
distribute space as if it did not exist, and `Fill` is rejected on the positioned component
itself. The compiler verifies, at build time:

1. **containment** — inside the declaring `Row`'s bounds (row children) or the padded content
   box (top-level);
2. **no overlap** — against every other node, flow or positioned (Panels exempt);
3. **text budgets** — the widest approved translation must still fit the pinned box, so an
   internationalization growth *fails the compile*;
4. **golden evidence** — every positioned node automatically receives a `Bounds` golden
   reference (merged with `@safety_critical`'s entry when both apply).

The optional screen-level `surface: <W>px, <H>px;` declaration (right after `layout:`) pins the
authored surface against the build configuration, and the generated module always exports
`GENERATED_MEDUI_SURFACE` so the application configures `UiSdkConfig` from the compiled truth.
