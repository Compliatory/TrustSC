# ADR-027: Bounded input events, update order and critical-action policy

## Status

Proposed; [amended 2026-12-05](#amendment-of-2026-12-05-185), and again for
[keyboard operation](#amendment-on-keyboard-operation-197).

§3 is implemented ([#82](https://github.com/Compliatory/TrustSC/issues/82)); §1, §2, §4, §5 and
the windowed adapter's order of §7 are implemented
([#83](https://github.com/Compliatory/TrustSC/issues/83)); §6 is implemented
([#85](https://github.com/Compliatory/TrustSC/issues/85)); §8 is implemented
([#84](https://github.com/Compliatory/TrustSC/issues/84)). The allocation-free claim is checked
([#86](https://github.com/Compliatory/TrustSC/issues/86)); its limits are listed in
[the architecture overview](../architecture.md#what-is-proven-allocation-free).

The change that added this record changed no code. It is delivered by
[#82](https://github.com/Compliatory/TrustSC/issues/82) to
[#86](https://github.com/Compliatory/TrustSC/issues/86); for what they have not yet delivered, the
behaviour described by [ADR-015](ADR-015-widget-organization-principles.md) is the behaviour of the
software.

It amends ADR-015, the record that describes input: its §2 (`FrameEvents`), §4 (`CriticalButton`
dispatch), §5 (`TextInput` editing) and §6 (focus and pressed state). The issue behind this record
also names [ADR-011](ADR-011-medui-safety-monitor-and-vulkan-viewport-contract.md) and
[ADR-013](ADR-013-host-preview-and-bounded-realtime-contract.md); neither describes operator input,
so neither is amended. The compiled screen contract (ADR-011) and the bounded realtime contract
(ADR-013) stay as they are.

## Context

Today the adapter (`adapters/trustsc-vulkan-winit/src/lib.rs`) does all of the interaction logic:

- pointer positions are scaled in `f64`, per axis, with no rounding rule, and compared as floats;
- a press searches the `Button` list, then the `CriticalButton` list, and takes the first match;
  `TextInput` is searched separately; nothing else stops a press;
- nothing cancels an armed press: focus loss, the cursor leaving the window and resizing are not
  handled, and a full queue only counts the dropped event;
- on `TriggerHalt` the adapter records an audit event and exits the event loop itself;
- `TextInputModel` and `FrameInputs::set_text` check one character set, the node's.

The MduX sibling specified the same area more strictly (its ADR-018 and ADR-019 at commit
`83eab2d9e6e5626419f651c582b08140284b519b`), and MedUI's `MEDUI-PROFILE-INTERACTION` version 1
(rules I01 to I06, pinned commit `9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb`) describes logical
observations of it. That profile is a candidate upstream. This record aligns with it where stated
and claims no support for it.

## Decision

### 1. Two vocabularies: platform events in, widget events out

The **platform event** is what the adapter queues. It is a closed set, defined in the governed
module `crates/trustsc/src/input.rs`:

| Event | Members and payload |
|---|---|
| pointer | `Down`, `Up`, `Move`, `Cancel`, with authored coordinates `(x, y)` as `i32` |
| key | `Down`, `Up`, with one key code: `CaretLeft`, `CaretRight`, `CaretHome`, `CaretEnd`, `DeleteBack`, `DeleteForward`, `FocusNext`, `FocusPrev`, `Commit`, `Cancel` |
| text | one Unicode scalar (`char`) that the platform has already composed |
| focus | `Enter`, `Leave`, for one node, or for the whole surface when no node is named |

The **widget event** (`WidgetEvent`) is what the application sees. It is the *resolved* event: the
result of hit testing, the press latch and focus handling, keyed by `source`. The governed module
produces it from platform events; the application never sees a coordinate or a key code.

The adapter maps keys as follows: Left, Right, Home, End to the caret codes; Backspace to
`DeleteBack`; Delete to `DeleteForward`; Tab to `FocusNext`; Shift+Tab to `FocusPrev`; Enter to
`Commit`; Escape to `Cancel`; typed characters and Space to text events. Only the primary pointer
button produces `Down` and `Up`. Key `Up` has no effect. The adapter reports window focus loss as
focus `Leave` with no node, and the cursor leaving the window as pointer `Cancel`.

Resolution, in the governed module:

| Platform events | Widget events |
|---|---|
| `Down` and `Up` on the same `Button` | `ButtonPressed { source }` |
| `Down` and `Up` on the same `CriticalButton` | `CriticalAction(ActionTrace)` (§8) |
| `Down` on a `TextInput`, `FocusNext`, `FocusPrev` | `FocusChanged`, then `CaretMoved` to the end of the content |
| `Down` elsewhere, key `Cancel`, surface focus `Leave` | `FocusChanged { source: None }`, if a field had focus |
| text, delete and caret keys, `Commit`, with a focused field | `CharTyped`, `Backspace`, `Delete`, `CaretMoved`, `TextCommitted` |

`FocusNext` and `FocusPrev` follow text inputs in document order and wrap. With no focused field,
`FocusNext` selects the first and `FocusPrev` the last. `FocusNext`, `FocusPrev` and key `Cancel`
also cancel the pending press. Editing events with no focused field produce nothing. A character
the field cannot accept (§6) produces no `CharTyped`.

### 2. A bounded queue, and what overflow does

Platform events enter a queue of caller-chosen capacity, `DEFAULT_FRAME_EVENT_CAPACITY` (64) by
default, allocated once. A push into a full queue drops the **newest** event and increments a
saturating drop counter, as `FrameEvents` does today. One exception to its effect: a dropped surface
focus `Leave` is still applied, after the accepted events, so that no field stays focused after the
window lost focus; `FrameEvents` has one slot more for it.

New: an overflow **cancels the pending press**, and **no activation is emitted for the whole
batch** that overflowed, including a `Down`/`Up` pair queued before the drop and consumed after it.
The batch ends unarmed, and the next batch starts normally. Cancelling the latch alone would not be
enough: a `Down` still in the queue would arm it again. Focus changes and edits in the accepted
part of the batch are still applied.

Consecutive pointer `Move` events are merged into the latest one at push time, so that mouse motion
alone does not fill the queue. With no valid coordinate mapping the adapter queues its `Cancel` once,
when the mapping is refused, not on each motion, for the same reason.

`FrameEvents` remains the bounded queue of widget events. One platform event yields at most two
widget events, so the adapter gives `FrameEvents` twice the platform queue's capacity and an
application that drains it each frame loses none.

### 3. Coordinates are normalised once, with integer floor arithmetic

The adapter converts winit's physical position to an integer physical pixel with `floor`, once.
The governed function then computes, per axis,

```text
authored = floor((physical - origin) * numerator / denominator)
```

rounding toward negative infinity (so `-1/2` gives `-1`), in 64-bit integers. `origin` is in
physical pixels. `numerator` and `denominator` are authored pixels per physical pixel, each in
`1..=4096`; any other value is `MalformedScale`. A result outside `i32` is
`CoordinateOutOfRange`, never a wrapped or clamped value.

The mapping is built from the framebuffer size and the authored size. The width ratio is reduced by
its greatest common divisor, and the height must carry the **identical** ratio. A non-integer ratio
such as 2/3 (a 1.5 times display) is a valid pair of integers and is accepted. A ratio that differs
between the axes is refused, and so is a reduced term above 4096. A float scale factor is never an
input.

While no valid mapping exists, the adapter queues no pointer position, queues a pointer `Cancel`,
and reports the refusal. A coordinate that cannot be normalised is handled the same way; it does
not count as an overflow drop. The mapping is rebuilt, and a pointer `Cancel` queued, on every
resize and scale-factor change.

MedUI's rule I01 and its `normalize-*` vectors state the scale as **device pixels per authored
pixel**, the inverse of the pair above: a vector's `scaleNumerator` is this `denominator`. The
origin is subtracted **before** scaling, as in I01 and in MduX's `normalizeSurfacePoint`; the
wording of [#82](https://github.com/Compliatory/TrustSC/issues/82), which subtracts it afterwards,
is not followed.

### 4. Hit policy: half-open, reverse paint order, every node occludes

A node covers a point when `x >= r.x && x < r.x + r.width`, and the same for `y`, computed in
64-bit sums. Nodes are searched from the last declared to the first. The first node that covers the
point wins, whatever its kind. If it is not a `Button`, `CriticalButton` or `TextInput`, the result
is no target: a label, image, panel, trace or viewport blocks the press. A point outside every node
is no target; it is never clamped to the nearest control.

A `CriticalButton` with an empty requirement, or with an event outside the closed `SystemEvent`
set, is a **refusal**, not "no target": nothing is armed, and the refusal is reported.

Declaration order matches what is visible only while the sole overlaps are the synthesised
`<row>-background` panels, which are declared before their row's children and drawn first, so they
never block them. The renderer does **not** draw strictly in declaration order: it draws by pass
(panels, viewports, images, traces, control faces, text). The compiler's overlap rule makes the two
agree today. Any change that allows another overlap (an overlay or modal layer) must first make
paint order and hit order the same, and must not rely on this clause as it stands.

> 2026-12-04: [ADR-029](ADR-029-nested-containers-column-grid-overlay.md) §7 (Proposed) decides how,
> for the `Overlay` container: paint follows node order wherever nodes overlap. Implemented by #105:
> `trustsc::paint_layers` and the renderer's per-layer passes. The compiler now lists only the
> backgrounds of top-level rows first, not every panel as the next paragraph says, and refuses a
> later background over an earlier node. #106 further refuses any later node over one that has a
> golden reference, an annotated background's own content excepted.

So that the synthesised panels never block a control drawn over them, the compiler lists them
before every other node ([#83](https://github.com/Compliatory/TrustSC/issues/83)); a row's own
declaration order would leave a positioned node declared before that row visible but blocked. A test
over each committed example screen checks that only an earlier panel is overlapped and that every
control is reached at its corners.

```json
{
  "justification_id": "JUS-010",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.4.2 Develop a detailed design for interfaces",
  "rationale": "The interface between the compiled screen and operator input is specified as one deterministic rule: half-open rectangles, reverse paint order and occlusion by every node, with a refusal for a critical control that cannot be traced. A control covered by other content then cannot be activated through it, and the rule can be tested without a window or a GPU.",
  "evidence_refs": [
    "docs/adr/ADR-027-bounded-input-and-critical-action.md",
    "crates/trustsc-ui-dsl-authoring/src/layout.rs",
    "adapters/trustsc-vulkan-winit/src/renderer.rs"
  ]
}
```

### 5. Press arms, release activates the same target

- `Down` on a `Button` or `CriticalButton` arms it, replacing any earlier arm. `Down` anywhere
  else, a `TextInput` included, disarms.
- `Up` activates only if the target under the release point is the armed node. It disarms in every
  case. `Up` with nothing armed does nothing.
- The pending press is cancelled by: pointer `Cancel`, surface focus loss, the cursor leaving the
  window, queue overflow, resize or scale-factor change, `FocusNext`, `FocusPrev` and key `Cancel`.

The latch holds one non-empty node id. A `Button` renders pressed only while it is armed and under
the pointer, as today.

```json
{
  "justification_id": "JUS-011",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.4.2 Develop a detailed design for interfaces",
  "rationale": "Activation is specified as a one-slot state machine with an enumerated list of cancellation causes, so that each way of invalidating a pending press is a stated, testable interface behaviour rather than a side effect of which window events an adapter happens to handle.",
  "evidence_refs": [
    "docs/adr/ADR-027-bounded-input-and-critical-action.md",
    "crates/trustsc/src/input.rs"
  ]
}
```

```json
{
  "justification_id": "JUS-012",
  "standard": "IEC 62366-1",
  "clause_ref": "IEC 62366-1:2015 §5.5 User interface design and implementation",
  "rationale": "Requiring press and release on the same control, and cancelling on focus loss, a lost event or a change of geometry, lets an operator abandon a press and keeps a control from being activated by input that no longer matches what the operator saw. This is a design measure against a use error; it is not evidence that the interface has been evaluated with users.",
  "evidence_refs": [
    "docs/adr/ADR-027-bounded-input-and-critical-action.md",
    "software_development_file/regulatory/IEC_62366/Usability_Engineering_File.md"
  ]
}
```

### 6. Editing: scalar positions, two bounds, no partial mutation

Positions are Unicode scalar indices over `[0, length]`. The operations are
`InsertScalar(char)`, `DeleteBack`, `DeleteForward` and `MoveCaret(position)`. Storage is reserved
once.

An insertion is checked in this order: the field is full (`length >= max_length`); the scalar is
not in the **font package's** repertoire (an empty repertoire refuses everything); the scalar is
not in the **node's** character set (an empty node set admits everything the font has). Further
refusals are "not focused" and "caret out of range". A refused operation changes nothing. A value
bound by the application for display is checked **whole** against the same bounds, and refused
whole, never truncated or filtered.

Focus `Enter` puts the caret at the end; `Leave` removes it. `Commit`, `Cancel`, `FocusNext` and
`FocusPrev` are reported as not consumed by the editor.

`TextInputModel::apply(&WidgetEvent)` stays the application's entry point. A widget event addressed
to its source was already resolved against focus, so it is applied without a preceding
`FocusChanged` (committed scenario scripts rely on this), and a `CaretMoved` beyond the end is
clamped to the length before it becomes a `MoveCaret`.

The compiled contract (`glyph_set_id`, `max_length`) does not change. Both bounds are resolved
to ascending, disjoint scalar ranges from the standard text package, which the build embeds, when
the field or its binding is constructed (`FieldBounds::resolve`). The font repertoire is every
scalar of every glyph set of that package: those it can draw one at a time, without shaping.

The operations are applied with `TextInputModel::apply_edit`, which requires focus.
`edit_would_be_accepted` answers the same question without changing anything. Deleting at an edge
is accepted and does nothing, as the shared I06 vectors require; MduX reports it as a refusal.

Out of scope: IME composition, selection, clipboard and paste, and a key-repeat policy (a repeat is
whatever the platform delivers).

### 7. Update order

One update, in this order:

1. consume one batch: the platform events accepted so far, resolved in order;
2. apply the resulting widget events to application state;
3. bind one snapshot of that state, including the injected time, to `FrameInputs`;
4. render that snapshot;
5. capture it, if the run captures.

A capture never shows input that has been accepted and not yet resolved. Input arriving during
steps 2 to 5 belongs to the next batch. Scenario replay (`run_scenario`) scripts widget events and
keeps the same order for steps 2 to 5.

### 8. The toolkit resolves and traces; the host executes

Activating a `CriticalButton` yields

```rust
pub struct ActionTrace<'a> {
    pub node_id: &'a str,
    pub requirement: &'a str, // never empty
    pub event: SystemEvent,   // NoOp or TriggerHalt
    pub sequence: u64,        // per run, starts at 1, saturates
}
```

as `WidgetEvent::CriticalAction(ActionTrace<'static>)`. `sequence` increases by one for each
critical activation and stops at `u64::MAX`. `NoOp` and `TriggerHalt` take the **same** path and
stay distinguishable by `event`.

The adapter records a `Runtime` audit event for every critical activation, before queueing the
widget event, and executes nothing. **The adapter no longer exits on `TriggerHalt`.** The input
closure returns `AppDirective::Continue` or `AppDirective::RequestStop`; on `RequestStop` the
adapter finishes the current update, then shuts the renderer down and exits. `run_scenario` does the
same: the update completes, and a later step that needs another one fails.

A halt must not disappear unnoticed in an application that did not move to this contract:

- **A screen declaring `TriggerHalt` with no input closure is refused at startup**, in every run
  mode (`--headless-smoke` included, so a build pipeline sees it), before any window exists. The
  error names the controls. There is no default that stops the loop: that would be the toolkit
  executing the halt again.
- A closure that receives a `TriggerHalt` activation and returns `Continue` is allowed, since the
  host may act on the halt without stopping the loop. The adapter prints
  `critical_halt_not_requested` so that an ignored halt is visible.
- If an application leaves widget events undrained until the queue is full, the lost critical
  action is printed and recorded on the audit trail.

The refusal cannot tell whether a registered closure handles the action: one that ignores it
compiles once it returns a directive. And the audit trail is held in memory: the windowed adapter
neither persists it nor exports it after startup.

> 2026-12-04: [ADR-031](ADR-031-audit-trail-ownership-and-bounds.md) (Accepted 2026-12-05, #171) bounds the
> trail and hands each event to a host sink as it is recorded; persisting it remains the host's.

What the examples do instead: no committed `.medui` screen declares `TriggerHalt` (`hello_world`
declares `NoOp` and registers no input closure; `class_c_monitor` has no `CriticalButton`), and
`class_b_device` and `class_c_vulkansc_device` open no window. The closure of `class_c_monitor`
returns `Continue`. The pattern for a `TriggerHalt` application, returning `RequestStop` and
labelled as demonstrator behaviour and not a clinical policy, is documented on `App::with_input`
and in [the safety-monitor contract](../dsl/safety-monitor-contract.md).

> Amendment of 2026-12-04 (#185), factual only; this record stays Proposed. Since #183 a committed
> screen does declare `TriggerHalt`: `examples/endoscope_monitor`, whose closure returns `Continue`.
> The "keyboard input still works" of §9 row 5 meant focus movement and text editing only: no key
> activated a `Button` or `CriticalButton`. Since #197 keys do
> ([below](#amendment-on-keyboard-operation-197)).

**Open for domain review:** what a halt means for a device, who executes it, how its execution and
failure are audited and persisted, how quickly it must happen, and what an orderly stop is. TrustSC
decides none of these and claims no clinical behaviour.

```json
{
  "justification_id": "JUS-013",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.4.2 Develop a detailed design for interfaces",
  "rationale": "The interface between the toolkit and the device software for a critical action is a data record carrying the node, its requirement, the closed event and a sequence number. The toolkit performs no device action, so the integrator can place, verify and audit the execution policy in its own software items.",
  "evidence_refs": [
    "docs/adr/ADR-027-bounded-input-and-critical-action.md",
    "crates/trustsc/src/input.rs",
    "software_development_file/regulatory/IEC_62304/SDD.md"
  ]
}
```

### 9. Behaviour changes for an existing application, and migration

| # | Today | After #82 to #85 | Migration |
|---|---|---|---|
| 1 | `TriggerHalt` records an audit event and exits the loop. | The application receives `CriticalAction`; the loop continues. | Register an input closure that handles the action and returns `RequestStop`, or performs the device's own policy. Without a closure the screen is **refused at startup**; a closure that ignores the action leaves the loop running, reported on stderr. |
| 2 | `CriticalButtonPressed { node_id, action }`, for `NoOp` only. | `CriticalAction(ActionTrace)`, for both events. | Match the new variant (compile error until done). |
| 3 | Only `TriggerHalt` records a runtime audit event. | Every critical activation does. | Review consumers of the audit export. |
| 4 | The input closure returns `()`. | It returns `AppDirective`; `run_scenario` takes the same signature. | Return `AppDirective::Continue` (compile error until done). |
| 5 | Float scaling, independently per axis. | Integer floor; different ratios per axis, or terms above 4096, refuse **all pointer input** until the geometry changes. | A window resized or clamped to another aspect ratio ignores the pointer; keyboard input still works. Keep the window at the authored aspect ratio. |
| 6 | Only buttons and inputs are searched. | Every node occludes. | None for compiled screens; check hand-built packages for overlaps. |
| 7 | An armed press survives focus loss, cursor exit and resize. | It is cancelled. | None. |
| 8 | Window focus loss keeps the text field focused. | Field focus is cleared. | The operator focuses the field again. |
| 9 | Overflow drops and counts. | It also suppresses all activation in that batch. | None; the operator presses again. |
| 10 | Input is hit-tested when the platform delivers it. | It is queued and resolved at the next update. | None for `with_input` applications. |
| 11 | Shift+Tab moves forward; Tab and Escape leave a press armed. | Shift+Tab moves backward; all three cancel the press. | None. |
| 12 | `set_text` and typing check the node's character set. | They also check the font repertoire; editing operations report refusals; `TextInputModel` construction takes both bounds. | Update the constructor; handle the refusals. |

Typing ASCII within the node's character set, and press-and-release on an uncovered button at an
integer scale, behave as before.

## What this does not cover

Compared with `MEDUI-PROFILE-INTERACTION` version 1, TrustSC has no eligibility or disabled state,
no ancestor clip and no node removal at run time; no selection, paste or repeat rule; and no
snapshot identity. On focus, the caret goes to the end of the content, where I06 keeps the field's
current caret. No interaction profile is claimed, and a later claim must close these.

At a non-integer scale, the pixel centres the renderer fills and the floor rule above can disagree
by one physical pixel at a rectangle edge. They agree at integer scales, which #82 tests at 1 and
2 times.

## Alternatives considered

- **Keep resolution in the adapter.** Rejected: it cannot be tested without a window, and a second
  adapter would write it again.
- **Only cancel the latch on overflow.** Rejected (§2).
- **Letterbox, or scale each axis separately, instead of refusing.** Letterboxing needs a renderer
  change and is left open. Separate axis scales are rejected by the contract this record follows.
- **Keep the adapter's exit on `TriggerHalt` as a default.** Rejected: the toolkit would go on
  executing a device action whose policy it does not know.

## Amendment of 2026-12-05 (#185)

This record stays Proposed.

### The halt policy (answers §8, "Open for domain review")

**The toolkit decides none of it.** Each of the following is an obligation of the integrating
manufacturer, recorded in the
[software detailed design](../../software_development_file/regulatory/IEC_62304/SDD.md) and the
[risk management file](../../software_development_file/regulatory/ISO_14971/Risk_Management_File.md):
what a halt means for the device; which software executes it; how its execution and its failure are
audited and persisted; how quickly it must happen; and what an orderly stop is. This allocates the
questions; it answers none of them for any device, and TrustSC claims no clinical behaviour. A
registered input closure may ignore a halt (the one in `examples/endoscope_monitor` returns
`Continue`), and the startup refusal does not detect that.

### Limits of the implementation

Read from the code; none was tried on a real window, keyboard or touchscreen.

- **No button could be operated by keyboard** when this was written. Closed by #197
  ([below](#amendment-on-keyboard-operation-197)).
- **Touch is not handled.** The adapter handles no `WindowEvent::Touch`; where the platform reports
  touch only that way, a touchscreen does nothing.
- **Pointer input can be lost altogether.** A window whose width and height ratios differ refuses all
  pointer input (§3), reported on stderr only. A device without a keyboard can then operate no
  control, halt included.
- **Text events are not as §1 says.** §1 calls a text event one scalar "that the platform has already
  composed". The adapter takes the characters of winit's `logical_key`, not of `KeyEvent::text`,
  which winit documents as holding the produced text, dead-key cases included. It also reads no Ctrl
  state, and `logical_key` ignores that modifier, so Ctrl+V would type `v`.
- A `CriticalButton` has no pressed appearance (§5 speaks of `Button` only).
- A critical press suppressed by queue overflow is not on the audit trail
  ([ADR-031](ADR-031-audit-trail-ownership-and-bounds.md)).

The comment on `resolve_press` that still described every panel as listed first is corrected with
this amendment.

### Keyboard operation is required (decided 2026-12-05)

Some target devices have a keyboard and others do not. Therefore:

- **operating buttons by keyboard is required**;
- **nothing may depend on a keyboard being present:** every function stays operable without one.

This amendment defined neither the focus order nor the activation key; the next one does. The
decision does not say whether touch is supported.

### Left open

- Refusal of pointer input on an unsupported geometry: keep it, letterbox, or add a visible
  indication or an event to the host.
- Suppressed critical presses: leave them unrecorded, or record them.
- Touch and modifier keys: declare touch unsupported and ignore modified characters, or implement
  them.

## Amendment on keyboard operation (#197)

This record stays Proposed. It implements the decision of 2026-12-05 above. Each choice that is a
clinical or usability judgement was taken conservatively and is open to the maintainer and to domain
review; none has been evaluated with users, and none was tried on a physical keyboard.

### Focus order

- One focus slot, shared by text inputs and buttons: the focus is on one control or on none.
- The order is the compiled node order of every `Button`, `CriticalButton` and `TextInput` that the
  pointer can reach, that is, has a point no later node covers (§4). It is computed once, when
  `InputResolver` is built, and wraps. A fully covered control is in neither path; a partly covered
  one is in both.
- Nothing is focused at the start, so no control, critical or not, has an initial focus. Neither the
  application nor a platform focus event can put the focus on a button. The first `FocusNext` takes
  the first control of the order, which may be a critical one.
- `FocusNext` (Tab) and `FocusPrev` (Shift+Tab) now stop on buttons, so moving between two text
  inputs can take more presses than before.
- Escape, any pointer press and surface focus loss leave a button. A pointer press never gives a
  button the focus. A button's focus is presentation state: the application gets no event for it,
  only `FocusChanged { source: None }` when a text input is left for it.

### Activation

- **Enter is the one activation key** (the platform event `Commit`). Space does not activate: it is
  a character an operator types.
- As for a pointer press (§5), Enter going down arms the focused button and Enter going up activates
  it. The pointer's latch and the key's are separate: neither releases the other.
- Both go through `resolve_press`, at a point of the button: same refusal of an untraced control,
  same `WidgetEvent`, same `ActionTrace` sequence, same audit record before queueing (§8). The
  startup refusal of a `TriggerHalt` screen without an input closure is unchanged.
- The key press is cancelled by `FocusNext`, `FocusPrev`, Escape, any pointer press, pointer
  `Cancel` (cursor leaving the window, resize, scale change), surface focus loss and queue overflow.
  An overflowed batch activates nothing.
- **A held key acts once.** The adapter marks the platform's auto-repeat of Enter as a repeat and
  the resolver gives a repeated `Commit` going down no effect ([below](#alignment-with-the-medui-keyboard-profile-249)).
  Enter held while the focus moves activates nothing. A surface focus loss clears the arm and the
  button's focus, since the release may never be reported.
- The adapter ignores key events the platform synthesises on a window focus change, and marks
  Enter with Shift, Control, Alt or Super held as modified (below).
- With a text input focused, Enter commits the text and Space types; no button is reached. A held
  Enter now commits once, not once per repeat.
- The input path still allocates nothing after construction.

### Focus indicator

A focused button has two bands inside its face: a light one at the edge, a dark one within it, each
3 authored pixels, or 2 where the label is close (`trustsc::focus_ring`). A side with less than
4 pixels between label and edge has no band; at least the top and bottom, or the left and right,
must have one. The bands never reach the label, whose approved colour pair and contrast are
unchanged, and never leave the button, so they cover no neighbour. Frames with no focused button are
drawn as before: the committed verification files did not change. **The Vulkan renderer refuses, at
construction, a screen with a button that has no room for the bands** (windowed, `--verify-ui` and
`--manual-capture`; not `--headless-smoke`, which builds no renderer). The compiler does not check
this. The focused appearance is checked by one pixel test of the adapter, not by `--verify-ui`.
Where a later node partly covers a button, it covers that part of the ring too.

### Alignment with the MedUI keyboard profile (#249)

MedUI defines the rules as `MEDUI-PROFILE-KEYBOARD` version 1 (MEDUI-DEC-017, candidate, at MedUI
`0872dfa`), and MduX `develop` (Compliatory/MduX#433) implements them. MedUI is authoritative
(ADR-032). TrustSC does **not claim the profile**: that is the maintainer's decision, and the profile
needs `MEDUI-PROFILE-INTERACTION`, which has no adapter here yet (#241). The 32 `keyboard-*` vectors
run against `InputResolver` in `crates/trustsc/tests/shared_keyboard_vectors.rs`, and all agree. The
test says how a vector's logical scene is mapped; two vectors (`remove`, `eligibility`) go through
the node-level focus `Leave`, because a compiled screen has no scene change, and the vectors'
`selection` and `caret` are not judged (the text model has no selection, and focusing a field puts
the caret at the end, §6).

What changed to agree with the profile:

- `InputEvent::Key` carries `repeat` and `modified`, as MduX's `KeyEvent` does. A repeated or a
  modified `Commit` going down arms and commits nothing (K02, K03). `Commit` going up with a
  modifier held never activates and withdraws the arm: modifiers held at either end withhold the
  activation. The old rule that the resolver ignores a second `Commit` down until it sees the
  release, and the memory of a dropped release, are gone: the explicit flag replaces them. A second
  unmarked `Commit` down re-arms, as the profile says.
- Shift counts as a modifier, as in MduX (the adapter previously ignored Shift+Enter's shift).
- `Commit` going down on a focused text input is one commit, and an overflowed batch suppresses it
  as it suppresses an activation (K03, I04). It was not suppressed before.
- A pointer release clears a key arm without activating it (K02). It did not before.
- The adapter forwards the repeat of caret movement and deletion (profile I06), and drops the
  repeat of a character, of Space, of Tab and of Escape. Characters were forwarded before, against
  I06; Tab and Escape repeats now match MduX.

Already the same, kept: edge deletion and navigation do nothing (MduX also stopped refusing them);
a primary press focuses the text input it hits and otherwise clears focus; nothing is focused at the
start; the order is the compiled node order over what a pointer can reach; Space activates nothing;
the key never touches the pointer's latch.

**Shift+Tab (`FocusPrev`) stays, as a maintainer decision.** The profile has no backward traversal;
MduX adds it, and TrustSC has had it since #83. It is an addition by both, not a rule of the
profile, so it is neither removed nor claimed. If the profile stays silent, the maintainer decides
whether to propose it to MedUI or to drop it here.

Differences that remain, read from MduX's source and not run: MduX tracks which of two physical
Enter keys owns the press (`EnterKeyOwner`), TrustSC does not; MduX's scenario format records
neither `repeat` nor `modified`, and TrustSC's scenario format carries no key or pointer events at
all (#265), so the shared `endoscope-monitor-basics` scenario cannot be aligned or replayed here.
`examples/endoscope_monitor` does not depend on Enter focusing the patient field: it has no
scenario, no text input handler, and Enter has never focused a field in TrustSC.

### Without a keyboard, and touch

Nothing depends on a keyboard: no control needs a key, pointer behaviour is unchanged, and a screen
never operated by keyboard never shows the ring. **Touch is not part of the decision and is not
implemented**; the adapter handles no `WindowEvent::Touch`. Where pointer input is refused (§3), a
keyboard, if present, still operates the controls.

### Left open

- Whether a critical button needs more than one Enter (a confirmation, a hold, another key).
- Whether Space should activate too.
- The audit record and `ActionTrace` do not say whether a key or the pointer activated.
- A `CriticalButton` still has no pressed appearance; the focus ring is all it shows.
- An application cannot choose the focus order, or place the focus.

```json
{
  "justification_id": "JUS-020",
  "standard": "IEC 62366-1",
  "clause_ref": "IEC 62366-1:2015 §5.5 User interface design and implementation",
  "rationale": "Keyboard operation starts with no focus, shows the focused control, activates on release of a single key that acts once however long it is held, and shares the pointer's resolution and trace. These are design measures against unintended activation; they are not evidence that the interface has been evaluated with users.",
  "evidence_refs": [
    "docs/adr/ADR-027-bounded-input-and-critical-action.md",
    "crates/trustsc/src/input.rs",
    "crates/trustsc/src/focus_ring.rs",
    "software_development_file/regulatory/IEC_62366/Usability_Engineering_File.md"
  ]
}
```

## References

- MduX [`ADR-018`](https://github.com/ambroise-leclerc/MduX/blob/83eab2d9e6e5626419f651c582b08140284b519b/docs/adr/ADR-018-bounded-input-and-update-order.md)
  and [`ADR-019`](https://github.com/ambroise-leclerc/MduX/blob/83eab2d9e6e5626419f651c582b08140284b519b/docs/adr/ADR-019-windowed-presentation-and-input-adapter.md)
- MedUI [`spec/profiles.md`](https://github.com/Compliatory/MedUI/blob/9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb/spec/profiles.md)
  and [`MEDUI-DEC-008`](https://github.com/Compliatory/MedUI/blob/9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb/decisions/MEDUI-DEC-008-interaction-profiles.md)
- Issues [#80](https://github.com/Compliatory/TrustSC/issues/80) to
  [#86](https://github.com/Compliatory/TrustSC/issues/86)
