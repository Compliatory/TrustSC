# MedUI DSL safety-monitor contract

## `@safety_critical`

The first slice supports:

```text
@safety_critical(cv_check: [Bounds, ColorHash])
```

This emits a golden-reference entry with:

- `node_id`
- `bounds`
- `text_key` when applicable
- `color_token` when applicable
- `cv_checks`

Per-kind semantics of the optional fields:

| Kind | `text_key` | `color_token` |
|---|---|---|
| `CriticalButton` | its label key | its color token |
| `Label` (positioned only) | its text key | its color token |
| `NumericDisplay` | `None` (digits vary at runtime by design) | its color token |
| `StatusIndicator` | `None` | `None` |
| `Clock`, `VulkanViewport`, `SignalTrace` (positioned only) | `None` | `None` |
| `Image` (positioned only) | `None` (pixel content is baked evidence, not text) | `None` |

"Positioned only" kinds take no `requirement`, so they cannot be annotated: their only reference is
the automatic `Bounds` one below.

Dynamic kinds pin their *bounds* (and color where meaningful): the reference tells the safety
monitor **where** critical content must appear and in what tint — the varying content itself is
governed by the bounded realtime path (ADR-013), not by a static reference.

## Positioned nodes are golden evidence (ADR-014)

Every node with an explicit `position:` receives an **automatic** golden reference carrying
`Bounds`, even without `@safety_critical` — a declared position is a safety-relevant claim and
becomes reproducible, machine-checkable evidence. When a positioned node also carries
`@safety_critical`, the compiler emits **one merged entry** (deduplicated union of cv_checks),
never two entries per node id. Synthetic `Panel` background nodes never receive golden
references (underlays by definition).

## Critical actions: the toolkit traces, the host executes

Activating a `CriticalButton` hands the application `WidgetEvent::CriticalAction(ActionTrace)`: the
node id, its requirement (never empty), its event (`NoOp` or `TriggerHalt`) and a sequence number
that increases by one per critical activation of the run
([ADR-027](../adr/ADR-027-bounded-input-and-critical-action.md) §8). The adapter records a `Runtime`
audit event, hands it to the sink registered with `App::with_audit_sink`
([ADR-031](../adr/ADR-031-audit-trail-ownership-and-bounds.md)) and executes nothing. An activation suppressed by a queue overflow yields none of this.

- A keyboard activation (Tab to the button, Enter, on release) yields the same event, trace and
  audit record as a pointer press (ADR-027, amendment on keyboard operation).
- **`TriggerHalt` does not stop anything by itself.** The input closure registered with
  `App::with_input` returns `AppDirective::RequestStop` to end the presentation loop after the
  current update, or `AppDirective::Continue`.
- A screen declaring `TriggerHalt` with no input closure is refused at startup.
- A demonstrator may handle it as below. This is demonstrator behaviour, not a clinical policy.

```rust
for event in events.drain() {
    if let WidgetEvent::CriticalAction(trace) = event {
        if trace.event == SystemEvent::TriggerHalt {
            directive = AppDirective::RequestStop;
        }
    }
}
```

What a halt means for a device, who executes it, how its execution and failure are audited and
persisted, how quickly, and what an orderly stop is belong to the integrating manufacturer and are
**open for domain review**.

## Current runtime/governance expectation

- `@safety_critical` promotes `requirement` to mandatory, so every annotated node is traceable:
  - an annotated `Button`, `TextInput`, `Column`, `Grid` or `Overlay` without one fails to compile
    with `MEDUI-E070`
  - `Label`, `Clock`, `Image`, `SignalTrace` and `VulkanViewport` take no `requirement`, so
    annotating one fails with `MEDUI-E070` too (#188); to migrate, remove the annotation
  - a kind that always requires it (`CriticalButton`, `NumericDisplay`, `StatusIndicator`) reports
    `MEDUI-E012` instead
- consequently no `.medui` source can ask for `ColorHash` on a `Label`, the one node kind the tint
  check applies to: see ADR-026, amendment for #188
- the generated golden reference is static build output
- golden references now have a real automated consumer: `--verify-ui`
  ([operator guide](../verification/ui-verification.md), ADR-016) renders the compiled screen
  offscreen and checks every golden reference's `Bounds` (property-based, every backend) and, on
  lavapipe, its `ColorHash` (exact, gated by a committed baseline — see that page's Tier-2
  section for the honest caveat: no baseline is committed anywhere in this repository yet, so
  `ColorHash` self-bootstraps rather than gates until one is)

Future work may add generated C-compatible tables for external safety monitors — `--verify-ui`'s
check engine (`crates/trustsc-ui-verify`) is deliberately pure and dependency-free so an external
monitor could reuse its check logic directly rather than reimplementing it.

What each check computes, and under which versioned identity, is recorded in
[ADR-026](../adr/ADR-026-locally-versioned-observation-profiles.md) (proposed). `Bounds` and
`ColorHash` here are not aliases for the shared MedUI rendered rules.
