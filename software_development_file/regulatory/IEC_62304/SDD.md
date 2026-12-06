# Software Design Description (SDD) — TrustSC

> Filled-in example for TrustSC itself. See
> [`software_development_file/templates/IEC_62304/SDD.md`](../../templates/IEC_62304/SDD.md) for the
> blank template.

## Document control

- **Software item(s) covered:** the governed crates listed in the SAD's crate map (see
  [`SAD.md`](SAD.md) §2)
- **Version:** see `Cargo.lock`

## 1. Purpose and scope

This SDD details the internal design of TrustSC's governed crates, one level below the
architectural interfaces described in [`SAD.md`](SAD.md).

## 2. Detailed design per software unit

> `IEC 62304:2006 §5.4.1 Refine the software architecture into a detailed design`

### Unit: `trustsc-core`
- **Responsibility:** device metadata (`DeviceContext`), `SafetyClass` (B/C only — no Class A),
  `DeterminismPolicy`, `ValidationError`/`TrustScResult`. Everything else in the workspace builds on it.

### Unit: `trustsc-governance`
- **Responsibility:** `Requirement`/`Hazard`/`VerificationCase`/`ProblemReport`, the `AuditEvent`
  trail, and `ComplianceProgram`, which ties requirements to verifications and exports a trace
  matrix (`trace_rows()`/`trace_matrix_export()`). The trail is held in memory and bounded: when
  full it drops the newest event and counts it
  ([ADR-031](../../../docs/adr/ADR-031-audit-trail-ownership-and-bounds.md)).

### Unit: `trustsc-ui`
- **Responsibility:** Vulkan/Vulkan SC UI policy — `UiSdkConfig`, `GraphicsProfile`,
  `MedicalUiRuntime`, deterministic `FrameStatistics`, and the `CompiledScreenPackage`/`CompiledNode`
  types consumed by generated MedUI DSL output.
- **Annotation rule (host compiler):** `trustsc-ui-dsl-authoring` refuses `@safety_critical` on a
  node without a requirement, including a component that takes none (`MEDUI-E070`, #188). A package
  built by hand is not checked. Verification:
  `crates/trustsc-ui-dsl-authoring/tests/container_safety.rs`.

### Unit: `trustsc-text-authoring` / `trustsc-text-runtime`
- **Responsibility:** full Unicode/shaping/bidi handling entirely offline
  (`compile_text_package`, host-side); the runtime side (`TextRuntime`, `GlyphDrawCommand`) is a
  no-allocation consumer of the pre-compiled, immutable `TextPackage` — no shaping or fallback logic
  runs on-device ([ADR-001](../../../docs/adr/ADR-001-safety-critical-text-rendering-architecture.md)).

### Unit: `trustsc-ml-runtime`
- **Responsibility:** `Classifier1D<'a, MAX_UNITS, MAX_OUT>` — a zero-allocation,
  `#![forbid(unsafe_code)]` inference engine using strictly-ordered scalar arithmetic (no SIMD, no
  FMA). `new(package, approved)`, the only constructor, first recomputes the package's content
  digest and refuses a difference from the recorded one (`ModelDigestMismatch`), then a difference
  from the `ModelApproval` the application states (`ModelNotApproved`), then re-runs every baked golden self-test vector and fails
  closed on any bit-mismatch
  ([ADR-017](../../../docs/adr/ADR-017-zero-soup-ml-inference-pipeline.md), amendment of #169). The
  checks are made at construction: corruption afterwards is not detected, nor an approval changed
  together with the package or derived from it (amendment of #182).

### Unit: `trustsc-ml-static`
- **Responsibility:** the `no_std`, no-`alloc` model path: `StaticModelPackage` and its
  validation, the inference kernels `trustsc-ml-runtime` also calls, and `StaticClassifier1D`
  with the same content-digest check (`ModelError::DigestMismatch`, `sha2` with no default
  features), the same required `ModelApproval` (`ModelError::NotApproved`), which it defines, and
  golden self-test, the exponential being supplied by the platform
  ([ADR-017](../../../docs/adr/ADR-017-zero-soup-ml-inference-pipeline.md), amendments of #94 and
  #169 and #182). It holds the one definition of the model digest. The same limits as the heap path apply.

### Unit: `trustsc-draw`
- **Responsibility:** the `no_std`, dependency-free draw list: vertices, `u32` indices and draw
  commands in storage the caller owns, a declared worst-case cost per primitive, and appends that
  record a whole primitive or nothing. It holds solid, coverage and sampled quads, and tessellates
  solid rounded rectangles, borders, lines, arcs and rings with its own cosine, sine and square
  root, so that their vertices do not depend on a platform maths library. A clip, which only
  narrows and keeps the one in force when refused, and a constant per-primitive opacity are applied
  where primitives are appended; the adapter draws panels and interactive chrome from two such
  lists, whose worst case `trustsc::screen_draw_cost` states and the adapter checks at bind
  ([ADR-028](../../../docs/adr/ADR-028-governed-draw-list-and-tessellated-primitives.md)).

### Unit: `trustsc::paint_layers`
- **Responsibility:** a pure function of a compiled screen's node list, evaluated once at bind,
  that gives each node a paint layer such that, wherever two nodes overlap, the later one (which a
  press resolves to first) is also painted on top. The renderer repeats its passes per layer and
  merges no draw command across layers
  ([ADR-029](../../../docs/adr/ADR-029-nested-containers-column-grid-overlay.md) §7). Tests:
  `crates/trustsc/src/paint_layers.rs` and the offscreen paint-layer tests of
  `adapters/trustsc-vulkan-winit`.

### Unit: `trustsc` (facade)
- **Responsibility:** re-exports the above plus `FrameworkBuilder`/`Framework`,
  `screen_text::ScreenTextLayout`, the standard Roboto text package, the ML types, and the
  `include_medui_screen!`/`include_model!` macros.

## 3. Interface detailed design

> `IEC 62304:2006 §5.4.2 Develop a detailed design for interfaces`

`FrameworkBuilder::with_screen(&'static CompiledScreenPackage)` derives a `UiComponent` per
requirement-bearing screen node automatically, resolving its label from the standard approved text
package — the concrete mechanism letting an application skip hand-writing `UiComponent`s for its
screen while still satisfying `ComplianceProgram`'s requirement-linkage check (see
[`docs/iec62304/02-development-planning-and-requirements.md §5.2.5`](../../../docs/iec62304/02-development-planning-and-requirements.md#525-requirements-approval)).

## 4. Detailed design verification

> `IEC 62304:2006 §5.4.3 Verify the detailed design`

Each governed crate carries its own `cargo test` suite; `.github/workflows/ci.yml` runs
`cargo test --locked --quiet` across the whole workspace on every push. `--verify-ui` additionally
exercises rendered UI output against compiled bounds
([ADR-016](../../../docs/adr/ADR-016-automated-ui-verification-and-manual-generation.md)).

## 5. Prospective input requirements

The requirements below are **proposed**, and not yet implemented unless the row says so. They
record what
[ADR-027](../../../docs/adr/ADR-027-bounded-input-and-critical-action.md) would require of the input
path; the software today behaves as
[ADR-015](../../../docs/adr/ADR-015-widget-organization-principles.md) describes elsewhere. No
verification evidence exists for the unimplemented ones, and none is an entry of a `trustsc-governance` program.

| Id | Proposed requirement | Delivered by |
|---|---|---|
| REQ-TSC-INPUT-001 | Platform input is a closed event vocabulary, queued with a fixed capacity; overflow drops the newest event, counts it and suppresses activation for that batch. | #83 (implemented; unit tests in `crates/trustsc/src/input.rs` and `adapters/trustsc-vulkan-winit`) |
| REQ-TSC-INPUT-002 | Pointer coordinates are mapped once by integer floor arithmetic; an invalid or per-axis-different scale is refused. | #82 (implemented; unit tests in `crates/trustsc/src/input.rs` and `adapters/trustsc-vulkan-winit`) |
| REQ-TSC-INPUT-003 | A press resolves through every node in reverse paint order; an untraced critical control is refused. | #83 (implemented; unit tests in `crates/trustsc/src/input.rs`, screen checks in `examples/`) |
| REQ-TSC-INPUT-004 | A control activates only on release over the armed target; the listed cancellation causes disarm it. | #83 (implemented; unit tests in `crates/trustsc/src/input.rs`; the window events that cause cancellation are translated in `adapters/trustsc-vulkan-winit`, not exercised with a real window) |
| REQ-TSC-INPUT-005 | Text editing is scalar-indexed, bounded by length, font repertoire and node set, with no partial change. | #85 (implemented; unit tests in `crates/trustsc/src/input.rs` and `crates/trustsc/src/realtime.rs`, allocation check in `tools/trustsc-alloc-check`) |
| REQ-TSC-INPUT-006 | Input is resolved and applied before one snapshot is bound, rendered and captured. | #83 (implemented in the windowed event loop; no automated test of the loop) |
| REQ-TSC-INPUT-007 | A critical activation is returned to the host with node, requirement, event and sequence; the toolkit executes no device action. | #84 (implemented; unit tests in `crates/trustsc/src/input.rs`, `crates/trustsc/src/verify_scenario.rs` and `adapters/trustsc-vulkan-winit`; the windowed loop's stop is not exercised by an automated test) |
| REQ-TSC-INPUT-008 | The input path allocates nothing after construction. | #86 (implemented for the governed path; allocation checks in `tools/trustsc-alloc-check`; `FrameInputs` refusals included since #148; renderer and event loop not covered) |
| REQ-TSC-INPUT-009 | Every button and text input the pointer can reach can be operated by keyboard, in node order from no initial focus; Enter activates a focused button on release, once however long it is held, never with a modifier held, through the pointer's resolution and trace; the focused button is shown clear of its label; nothing requires a keyboard. | #197, #249 (implemented; the 32 `keyboard-*` vectors of the pinned MedUI in `crates/trustsc/tests/shared_keyboard_vectors.rs`; unit tests in `crates/trustsc/src/input.rs`, `crates/trustsc/src/focus_ring.rs` and `adapters/trustsc-vulkan-winit`, allocation check in `tools/trustsc-alloc-check`; no physical keyboard tried; touch not implemented) |

The policy for executing a critical action belongs to the integrating manufacturer
([ADR-027](../../../docs/adr/ADR-027-bounded-input-and-critical-action.md), amendment of 2026-12-05,
Proposed). For each critical action the integrator defines and verifies:

- what a halt means for the device;
- which software item executes it;
- how its execution and its failure are audited and persisted;
- how quickly it must happen;
- what an orderly stop is.

TrustSC answers none of these. TrustSC records a
`Runtime` audit event, hands it to the host's sink if one is registered
(`App::with_audit_sink`, [ADR-031](../../../docs/adr/ADR-031-audit-trail-ownership-and-bounds.md))
and returns the action; it does not persist that trail, stop the device or claim any clinical
behaviour. The integrator registers the sink and owns durable storage, detection and handling of a
failed write, integrity, access control, retention and timestamps (an event carries none); an
abrupt stop before the sink returns loses the event. A screen declaring `TriggerHalt` with no input closure is
refused at startup, which does not establish that a registered closure handles the halt: the
integrator verifies that.

## Justification records

```json
{
  "justification_id": "JUS-002",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.4.1 Refine the software architecture into a detailed design",
  "rationale": "trustsc-ml-runtime's Classifier1D checks the package content digest against the recorded and the application-approved values and re-runs baked golden self-test vectors at construction, failing closed on any mismatch, giving the unit-level detailed design a runtime self-check beyond what a build-time test suite alone provides.",
  "evidence_refs": [
    "docs/adr/ADR-017-zero-soup-ml-inference-pipeline.md",
    "crates/trustsc-ml-runtime"
  ]
}
```
