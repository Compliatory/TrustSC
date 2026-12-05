# ADR-028: Governed draw list with tessellated primitives

## Status

Accepted (2026-12-05, maintainer decision, #185), following the
[review](../governance/proposed-adr-review-025-031.md).

Acceptance does not settle these points, which stay as they are:

- HAZ-DRAW-004 (thin aliased strokes) is open and has no issue: whether to leave it to each
  component's admission or to file one is not decided.
- A refused `add_*` ends the windowed run, not only the frame: whether to keep that or to define a
  degraded behaviour is not decided.
- The reference vectors of MduX#424 are unpublished; TrustSC's own pin stands until they are.

Read two statements with their limits: the bind-time budget covers the two solid lists only (text,
images, traces and the waterfall declare no cost), and no production code uses the curved
primitives, the coverage or sampled quads, clip or opacity.

The change that added this record changed no code. It is delivered by
[#97](https://github.com/Compliatory/TrustSC/issues/97) to
[#101](https://github.com/Compliatory/TrustSC/issues/101), under
[#95](https://github.com/Compliatory/TrustSC/issues/95). The Context section describes the renderer
as it was before that work.

Delivered so far, by #97: the crate, the list with its three quad primitives (§1, §2), `PrimitiveCost`
and `QUAD_COST` (§3) and the command merging rule.

Delivered by [#98](https://github.com/Compliatory/TrustSC/issues/98): the cosine and sine of §5, the
rounded rectangle and the border (§4, §6) with `ROUNDED_RECT_COST` and `BORDER_COST`. The reference
vectors of MduX#424 were still unpublished, so the vertex bits are TrustSC's own SHA-256 pin. They
were also compared once with a throwaway build of the reference's arithmetic at `83eab2d` (`g++` 15
and `clang++` 21, `-O0` and `-O2`, contraction off, x86-64): 400 001 angles and 9 408 rounded
rectangle and border cases, refusals included, gave identical bits. That build is not kept in the
repository and is no substitute for published vectors. A shape is checked for area before the
budget, so a shape that is both degenerate and too large for the list reports `DegenerateShape`.

Delivered by [#99](https://github.com/Compliatory/TrustSC/issues/99): the line, the arc and the ring
(§4, §6) with `LINE_COST`, `ARC_COST` and `ARC_SEGMENTS_PER_TURN`, and the square root of §5. The
vectors of MduX#424 were still unpublished. The crate now reproduces the vertex digest the reference
pins in its own `draw-tessellation-bits` test at `83eab2d`, which covers one of each curved
primitive; further vertex bits are TrustSC's SHA-256 pin. A throwaway build of the reference's
arithmetic, as for #98, also compared 300 000 pseudo-random line, arc and ring inputs, non-finite
and out-of-range ones included: acceptance, vertex bits and indices were identical.

Delivered by [#100](https://github.com/Compliatory/TrustSC/issues/100): the clip and the constant
opacity of §7, with `EmptyClip` and `UnsupportedOpacity`. Both are applied at the one place every
primitive is appended through, so none can omit them.

Delivered by [#101](https://github.com/Compliatory/TrustSC/issues/101): the adapter's consumption
(§2), the two solid lists and their bind-time check (§3), the scissor of §7 and the pixel tests of
§9. The cost function is `trustsc::screen_draw_cost`; each list's buffers are sized from it and a
screen above 4096 vertices, 6144 indices or 1024 commands in a list is refused with
`DrawBudgetError`. Only panels, button faces, input fields and the caret go through a list; text,
images, the signal trace and the waterfall keep their own paths, so no production content uses the
coverage or sampled mode or sets a clip yet. The adapter does not draw faces whose bounds have no
area, which painted nothing before. On lavapipe, the verification output and manual captures of
both examples, and a dump of every theme colour, tint and byte level through both lists, were
byte-identical before and after.

It extends [ADR-012](ADR-012-presentation-adapter-crates-and-shader-artifacts.md) (what crosses the
adapter boundary) and [ADR-013](ADR-013-host-preview-and-bounded-realtime-contract.md) (the bounded
per-frame path). Neither is withdrawn.

## Context

The renderer (`adapters/trustsc-vulkan-winit/src/renderer.rs`) derives geometry from the screen
bindings itself and records Vulkan calls from it:

- **Paint is by pass, not by node declaration order**: panel underlays, then viewport waterfalls
  (depth-tested), governed images, signal traces, interactive chrome (button faces, critical button
  faces, input fields, caret), and text last (static runs, dynamic standard text, numeric displays,
  status indicators). [ADR-027](ADR-027-bounded-input-and-critical-action.md) §4 relies on this
  agreeing with hit order only because the compiler refuses other overlaps.
- The only shapes are filled axis-aligned rectangles, textured quads, the trace's line strip and
  the waterfall mesh.
- Only a viewport gets a scissor of its own. Every other pass sets the scissor to the whole surface.
- Limits are separate capacities: the chrome vertex capacity computed at bind time (one quad per
  face or field, plus one caret), `DYNAMIC_RUN_CAPACITY` per text run and the per-trace sample count.
  No primitive declares a cost.

The existing pipelines fix what a draw list can feed without a shader change:

| Pipeline | Shaders | Vertex consumed today | Other inputs | Blending |
|---|---|---|---|---|
| Solid (panels, chrome) | `flat.*` | position `vec2` in NDC, colour `vec4` (`f32`), 24 bytes | none | **off** |
| Coverage text | `hello_text.*` | position `vec2`, uv `vec2`, 16 bytes | push constants: `mat4` transform and **one text colour per draw**; atlas | on |
| Sampled image | `image.*` | position `vec2` in NDC, uv `vec2`, 16 bytes | image texture; **no colour or tint** | on |

Every curved or stroked shape needed by the planned components is therefore either new shader
work or triangles in the solid mode. The reference is MduX `mdux.draw` and its ADR-029 at commit
`83eab2d9e6e5626419f651c582b08140284b519b`; the decisions below follow it unless a deviation is
listed.

## Decision

### 1. A governed crate, `crates/trustsc-draw`

`#![no_std]`, `#![forbid(unsafe_code)]`, no allocation, **no dependency**. The issue allows
`trustsc-core`, but that crate uses `std` and has nothing the draw list needs, so depending on it
would stop the new crate building for a target without `std`. The crate therefore defines its own
integer rectangle (`RectI`: `x`, `y`, `w`, `h` as `i32`). CI builds it for `thumbv7em-none-eabi`
beside `trustsc-text-static`.

The adapter consumes the list. For migrated geometry it no longer derives vertices from node kinds
itself. The migration is staged ([#101](https://github.com/Compliatory/TrustSC/issues/101)).

### 2. The list

The caller owns the storage: slices of vertices, `u32` indices and commands, whose lengths are the
capacity. Counts are computed so that they cannot overflow (remaining capacity is subtracted, never
a total added to a limit).

- A vertex is `x`, `y`, `u`, `v` (`f32`) and `rgba` (`[u8; 4]`), `#[repr(C)]`, 20 bytes. Positions
  are pixels of the authored surface, origin top-left. Texture coordinates are normalised, and zero
  in the solid mode.
- Three modes match the three pipelines above: `Solid`, `Coverage` and `Sampled`. Indices are
  absolute within the list. Triangles are not culled, so winding carries no meaning.
- A command is a mode, a run of indices, a clip (`Option<RectI>`), a texture number and, for
  `Coverage`, the colour of the run, because that shader takes its colour from a push constant.
- A primitive extends the last command when mode, texture, clip and, for `Coverage`, colour are all
  the same; otherwise it is charged one new command. Commands are never reordered, so paint order
  within a list is insertion order.
- A `Sampled` quad has no colour: the image shader has no tint. Adding one while the opacity in force
  is below 255 is refused (`UnsupportedOpacity`) rather than drawn opaque.
- Every `add_*` either appends the whole primitive or fails with a typed error. After any failure
  the counts, the commands and the used part of the storage are unchanged; a budget refusal writes
  nothing at all.
- `DrawError` has `VertexBudgetExceeded`, `IndexBudgetExceeded`, `CommandBudgetExceeded`,
  `DegenerateShape`, `EmptyClip` and `UnsupportedOpacity`.

Without a shader change, the adapter converts at upload:

- positions to NDC with the arithmetic it uses today (`2x / width - 1` and `-1 + 2y / height`, in
  `f32`, against the authored surface size);
- in the solid mode, the colour attribute is read as `R8G8B8A8_UNORM`, which feeds the same `vec4`
  input of `flat.vert`;
- the solid pipeline used for the list has blending **on**, with the factors the text pipeline
  uses. Without it, opacity would have no effect. This is pipeline state, not a shader. Every theme
  colour has alpha 1 today, so existing frames are expected to be unchanged.

A theme colour (`f32`) becomes a byte by `floor(c * 255 + 0.5)` for `c` in [0, 1]. This quantisation
could move a channel by one level against today's float path, notably for derived tints; #101 proves
with captures that it does not, or reports the difference.

### 3. Budget

> 2026-12-04: [ADR-029](ADR-029-nested-containers-column-grid-overlay.md) §7 (Proposed) would repeat
> this pass sequence once per paint layer when nodes overlap. Implemented by #105: `DrawList::end_run`
> keeps a command from being merged across layers; budgets are unchanged.

`PrimitiveCost { vertices, indices, commands }` is summable, and each primitive exports the constant
that is its worst case:

| Primitive | Constant | Vertices | Indices | Commands |
|---|---|---|---|---|
| Quad (solid, coverage, sampled) | `QUAD_COST` | 4 | 6 | 1 |
| Line | `LINE_COST` | 4 | 6 | 1 |
| Rounded rectangle | `ROUNDED_RECT_COST` | 37 | 108 | 1 |
| Border | `BORDER_COST` | 72 | 216 | 1 |
| Arc or ring | `ARC_COST` | 130 | 384 | 1 |
| Clip or opacity change | none | 0 | 0 | 0 |

A screen's worst-case cost is the sum over its nodes, plus what is not a node (one caret when the
screen has a text input). The function lives in a governed crate that knows both the compiled screen
and `trustsc-draw`, not in `trustsc-draw` itself. It is computed **for each list the renderer
keeps** and checked against that list's declared capacity at bind time, before the first frame. A
screen that does not fit is a typed error naming the cost and the capacity.

An `add_*` error at run time fails the frame: the adapter returns the error and submits nothing for
it. A partly recorded list is never presented.

Because paint is by pass, one list drawn in one place cannot replace the solid geometry: panel
underlays are painted before viewports, images and traces, and the chrome after them. The adapter
keeps **two solid lists**, underlay and chrome, each drawn where its pass is recorded today. The
migration changes no pass order. A list's buffers are allocated once at bind time.

### 4. Tessellation, not shaders

Every new primitive is triangles in the solid mode. No shader changes and nothing under
`adapters/trustsc-vulkan-winit/shaders/generated/` is re-baked. **Curved and slanted edges are
aliased.** Segment counts are fixed, so a cost depends on the primitive's kind and never on a size:

- a rounded rectangle is a fan from its centre with 8 segments per corner; radius 0 is one quad;
- a border is a strip between the outer outline and an inner one inset by the thickness, with
  radius `max(radius - thickness, 0)`, wholly inside the rectangle;
- a line is one butt-ended quad;
- an arc takes `ceil(|sweep| * 64 / 360)` segments, between 1 and 64; its ends lie on the requested
  angles. A sweep of exactly 360 degrees closes on its first pair of vertices (128 vertices), which
  is a ring.

Angles are in degrees, 0 along +x, positive sweeps clockwise on screen. The triangles of one
primitive do not overlap, so a translucent primitive blends each pixel once.
The fixed counts bound how closely a large curve is followed (§9).

### 5. Deterministic trigonometry

The platform's `sin` and `cos` are not used: their last bit differs between libraries. The module's
own function follows the reference exactly, **in `f64`**, converting to `f32` only when a vertex is
stored (this overrides the "`f32` in, `f32` out" wording of
[#98](https://github.com/Compliatory/TrustSC/issues/98), which would not give the reference's bits):

1. `r = degrees % 360.0`, plus 360 if negative;
2. `quadrant = floor(r / 90.0 + 0.5)`, `offset = r - quadrant * 90.0`;
3. Taylor series of `offset` in radians, in Horner form and the reference's order of operations,
   sine to the 1/17! term and cosine to the 1/16! term;
4. rotate by `quadrant % 4`.

There is no fused multiply-add (`mul_add` is never called; Rust does not contract `a * b + c`). At
the cardinal angles the results are exactly 0 and ±1. An arc's start angle is reduced modulo 360
before offsets are added to it.

`core` has no stable `floor`, `ceil` or `sqrt`. The crate computes the two roundings with integer
conversions on values already bounded and non-negative, and implements the square root a line needs
as a correctly rounded one, tested against the host's. It takes no maths dependency. The claim covers
targets with IEEE 754 binary64 arithmetic without excess precision (so not x87-only x86).

Vertex positions are compared with the reference vectors of
[ambroise-leclerc/MduX#424](https://github.com/ambroise-leclerc/MduX/issues/424), not yet published,
as `f32` bit patterns. TrustSC's vertex layout differs from MduX's, so a digest of whole vertex
bytes is TrustSC's own pin and cannot equal MduX's.

### 6. Refuse, do not clamp

Each of these records nothing and returns `DegenerateShape`: a rectangle with `w <= 0` or `h <= 0`;
a negative radius or `2 * radius > min(w, h)`; a border thickness `<= 0` or
`2 * thickness > min(w, h)`; a zero-length line or a width `<= 0`; an outer radius or arc thickness
`<= 0`, a thickness above the radius, a zero sweep or `|sweep| > 360`; a non-finite value or a
coordinate outside `f32`; and a mesh whose triangles' summed absolute doubled area is zero once its
vertices are `f32`.

### 7. Clip and opacity

- `clip_to(rect)` intersects with the clip in force, so a clip only narrows. It returns `EmptyClip`,
  leaving the clip in force, for an empty rectangle, a negative origin, a far edge above `i32::MAX`
  (computed in `i64`) or an empty intersection. The caller must then not draw that content: the
  result is `#[must_use]`.
- `reset_clip()` is **public** and returns to no clip. It is the equivalent of the reference's
  `setClip(Rect{})`. The reference's general `setClip`, which can widen, is not provided; a parent
  clip is restored by reading it, resetting and calling `clip_to` again. `clear()` resets clip and
  opacity.
- A command's clip is in authored pixels. The adapter scales it to the swapchain extent and keeps it
  inside the framebuffer. No clip means the whole surface; a clip that falls wholly outside becomes
  an empty scissor, never the whole surface. When the window is not at the authored size, outward
  rounding can widen a clip by less than one physical pixel.
- `set_opacity(u8)` applies to each primitive as it is added:
  `a' = (a * opacity + 127) / 255` in integers. It is not group opacity: overlapping translucent
  primitives show through each other. Opacity 0 still records and charges the primitive.
- Neither change costs a vertex, index or command by itself. The next primitive after a clip change
  opens a new command.

### 8. Not included

Gradients, shadows, anti-aliased edges and paths. A gradient would make the contrast of content
depend on where it sits; shadows and anti-aliasing need shader work whose edge pixels differ between
implementations. Any of them needs a new decision. The signal trace, the waterfall, text and images
keep their current path in #101.

### 9. Verification

Costs, refusals and vertex bits are tested without a GPU, in debug and release, and filling a list is
checked to allocate nothing. Pixel tests compare a rendered mask with the ideal shape's signed
distance at each pixel centre, not with a golden image: at least **0.5 px inside** must be filled, at
least **0.5 px outside** must be ground, and the band between may be either. This is the reference's
tolerance, stricter than the 1 px in the wording of
[#101](https://github.com/Compliatory/TrustSC/issues/101). A deliberately wrong shape must fail. A
run without a Vulkan device says it was skipped, and the CI job that has lavapipe must run them.

Fixed segment counts mean the chords depart further from the curve as it grows, so this tolerance is
not true of every accepted shape. The largest departure is `r * (1 - cos(5.625 deg))` for a rounded
rectangle or border corner of radius `r` (about 0.0048 `r`) and `r * (1 - cos(2.8125 deg))` for an
arc or ring of outer radius `r` (about 0.0012 `r`). The 0.5 px tolerance is therefore claimed, and
tested, only for corner radii up to **96 px** and arc outer radii up to **384 px**. Larger radii are
still drawn, as in the reference, with visible facets: about 1 px at a 200 px corner radius. A
component that needs a larger curve must state the departure it accepts or obtain a new decision.

### 10. Hazards

> `ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`

| ID | Hazardous situation | Control | Status |
|---|---|---|---|
| HAZ-DRAW-001 | A draw budget overflow drops part of a screen, so a value or control is missing | Per-list cost check at bind (§3); all-or-nothing primitives; an error fails the frame | Implemented for the solid lists: all-or-nothing primitives (#97, #98, #99), bind check and failed frame (#101) |
| HAZ-DRAW-002 | A vertex differs between toolchains or targets, so the deployed frame differs from the verified one | Own arithmetic, no platform trigonometry, no FMA, pinned vertex bits (§5) | Implemented: every tessellated primitive (#98, #99) and the adapter's conversion (#101); host targets only |
| HAZ-DRAW-003 | A clip fails open, so content meant to be hidden covers other information | Clips only narrow; `EmptyClip` keeps the previous clip; the refused content is not drawn (§7) | Implemented: the list's clip (#100) and the adapter's scissor (#101); skipping refused content rests on the caller |
| HAZ-DRAW-004 | An aliased thin curve or diagonal is hard to read | None here: each component evaluates its minimum stroke | Open |

Severity, probability and acceptability are the device manufacturer's to estimate. The
[risk management file](../../software_development_file/regulatory/ISO_14971/Risk_Management_File.md)
points here.

```json
{
  "justification_id": "JUS-014",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.3 Software architectural design",
  "rationale": "Geometry moves into a governed, allocation-free software item with a stated interface to the adapter: caller-owned storage, typed refusals and a declared cost for each primitive. It can then be verified without a GPU, and the adapter's role is reduced to uploading and issuing what the list describes.",
  "evidence_refs": [
    "docs/adr/ADR-028-governed-draw-list-and-tessellated-primitives.md",
    "adapters/trustsc-vulkan-winit/src/renderer.rs"
  ]
}
```

## Alternatives considered

- **Signed-distance coverage in the shader.** Smoother curves and fewer vertices, but it needs
  per-fragment shape parameters, a shader re-bake, and derivative-based edges that are
  implementation-defined.
- **A radius-dependent segment count.** The cost would depend on a field's value.
- **A table of angles.** An arc's end would snap to a step, which is the wrong place for a value.
- **Clamping impossible shapes.** It silently draws a shape nobody declared.
- **One list for all solid geometry.** It would require changing the pass order (§3).

## Consequences

- Components can state their draw cost, and a screen that cannot fit fails before its first frame.
- A rounded rectangle costs 37 vertices where an analytic shader would need 4.
- Curves are aliased.
- Deviations from the reference: `u32` indices and a 20-byte vertex without a mode field (the mode is
  on the command); no rollback markers and no general `setClip`; sampled quads cannot be
  faded; a single `DegenerateShape` covers degenerate rectangles.
