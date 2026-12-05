# ADR-026: Locally versioned observation profiles for the rendered checks

## Status

Proposed; [amended 2026-12-05](#amendment-of-2026-12-05-185).

## Context

The checks `--verify-ui` runs (ADR-016) have names that also appear in the shared MedUI vocabulary,
with different meanings. `ColorHash` is a SHA-256 over a golden rectangle here and a
tint-composition predicate in the sibling MduX. `InkContainment` here is not the shared
`ink-containment/1`. A shared spelling is not evidence of a shared measurement.

Shared rules are about to be added beside these checks (#72, #74, #78, #79). Before any arithmetic
moves, each existing check needs an identity that can never be reinterpreted, and a written record
of what it computes. The shared rules referred to below are `MEDUI-PROFILE-RENDERED` version 1
(R01 to R04) in MedUI's
[`spec/profiles.md`](https://github.com/Compliatory/MedUI/blob/9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb/spec/profiles.md),
at the pinned commit. That profile is still a candidate upstream, and this record claims no support
for it.

> **Note, 2026-12-05.** MedUI 0.3.0 (`401bdcb`) marks `MEDUI-PROFILE-RENDERED` version 1 `stable`
> and adds that shared check identities carry exactly the shared outcome and that the producer's
> `configuration` token binds the ink-measurement ground and threshold and every check parameter.
> The envelope's token does not bind them yet ([#235](https://github.com/Compliatory/TrustSC/issues/235)).

As first written this ADR changed no code: §1 to §6 describe the six checks that existed then.
§7, added with [#78](https://github.com/Compliatory/TrustSC/issues/78), records the three checks
added beside them.

## Decision

### 1. One `ObservationProfile { id, version }` per predicate

An observation profile is a pair of a string `id` and a positive integer `version`.

- Ids are `trustsc.local/<name>`. The prefix says that the identity is TrustSC's own and is not a
  shared-contract identifier.
- A published `(id, version)` pair is immutable. A change that can alter an outcome or a measured
  payload value for the same inputs is a new version, never an edit of an existing one. This covers
  every constant, helper and rounding step described below, including the provisional contrast
  minimum.
- Frame bytes, compiled screen data, theme token values, the clear colour, glyph counts, baselines
  and excluded regions are inputs. Changing their values is not a new version. Changing how a
  predicate uses them is.

| Check (`CheckKind`) | Report `kind` | Profile | Shared rule |
|---|---|---|---|
| `GoldenBounds` | `golden_bounds` | `trustsc.local/ink-in-bounds` v2 (§2.2) | none |
| `InkContainment` | `ink_containment` | `trustsc.local/ink-containment` v2 (§2.3) | none |
| `ColorHash` | `color_hash` | `trustsc.local/raw-image-digest` v1 | none |
| `ChromeColor` | `chrome_color` | `trustsc.local/chrome-colour` v2 (§2.5) | none |
| `TextPresence` | `text_presence` | `trustsc.local/glyph-area-coverage` v3 (§2.6) | none |
| `TextContrast` | `text_contrast` | `trustsc.local/text-contrast` v1 | none |

A local predicate maps to a shared rule only when it computes exactly that rule. None of the six
does.

### 2. Inventory: the exact arithmetic of version 1

The sources are `crates/trustsc-ui-verify/src/checks.rs`, `contrast.rs`, `sha256.rs`, `lib.rs` and
`arithmetic.rs`.

#### 2.1 Common definitions

- **Frame**: `width`, `height` and tightly packed row-major RGBA8 bytes, top row first. The pixel at
  `(x, y)` is the four bytes at `(y * width + x) * 4`. It is *absent* if `x` or `y` is negative or
  not below the frame extent, or if the buffer is too short to hold those bytes.
- **Rectangle**: integer `x`, `y`, `width`, `height`, with half-open edges. Rectangle `A` *contains*
  `B` when each of the four edges of `B` is on or inside the corresponding edge of `A`.
- **Expanded and clamped by `m`**: `x0 = max(x - m, 0)`, `y0 = max(y - m, 0)`,
  `x1 = max(min(x + width + m, frame width), x0)`, `y1` likewise; the result is `[x0, x1)` by
  `[y0, y1)`.
- **Ink** against a background: at least one of the four channels, alpha included, differs from the
  background by **more than 8** (a difference of exactly 8 is not ink).
- **Theme byte** of a linear component `c`: `floor(c * 255 + 0.5)` in `f32`, clamped to `0..=255`.
  No transfer function is applied. A token's colour is the theme byte of its four components.
- **Face colour** of a node: for `Button` and `CriticalButton`, the colour of its colour token; for
  `TextInput`, `Theme.Colors.Neutral` with red, green and blue multiplied by `0.35` (alpha
  unchanged) before conversion to bytes; none for any other kind or an unresolved token.
- **Local background** at a point: the face colour of the first non-`Panel` node, in compiled node
  order, that contains the point and has one; otherwise the colour of the last `Panel`, in node
  order, that contains the point and whose token resolves; otherwise the caller's clear colour.

#### 2.2 `trustsc.local/ink-in-bounds` v1

Version 1; the build runs version 2 (amendment for #189 below).

Applies to each golden reference whose `cv_checks` include `Bounds`.

1. The search region is the golden rectangle expanded by **8** and clamped to the frame.
2. Take every present pixel of the region that is ink against its local background. Pixels belonging
   to a neighbouring node are not excluded.
3. The measured ink is the smallest rectangle holding all of them, or nothing.
4. Pass if there is no ink, or the golden rectangle contains the measured ink. Otherwise fail.

Payload: the golden rectangle, the measured ink rectangle or `null`, and the `contained` flag.

#### 2.3 `trustsc.local/ink-containment` v1

Version 1; the build runs version 2 (amendment for #170 below).

Applies to every compiled node except `Panel`.

1. The region is the node's bounds (not a golden rectangle) expanded by **8** and clamped.
2. Count each present pixel of the region that is outside the node's bounds, is ink against the
   **clear colour** (not the local background), and is not inside the bounds of any node with a
   different id, `Panel` nodes included.
3. Pass if the count is zero. Otherwise fail.

Payload: the count.

#### 2.4 `trustsc.local/raw-image-digest` v1

Applies to each golden reference whose `cv_checks` include `ColorHash`.

1. Concatenate the four bytes of every pixel of the golden rectangle, row by row from the top, left
   to right, with no header, padding or colour conversion. An absent pixel contributes four zero
   bytes. An empty rectangle gives the empty byte string.
2. The measured value is the SHA-256 of those bytes as 64 lowercase hexadecimal characters.
3. With no baseline for the node id the outcome is `NoBaseline`. With a baseline, pass if the two
   strings are equal, otherwise fail.

Payload: the baseline or `null`, and the measured digest.

#### 2.5 `trustsc.local/chrome-colour` v1

Version 1; the build runs version 2 (amendment for #107 below).

The sampled regions and the expected colour depend on the node kind:

| Kind | Expected colour | Sampled regions of bounds `(x, y, w, h)` | No check emitted when |
|---|---|---|---|
| `Panel` | its colour token | the bounds inset by **1** on every side | `w <= 2` or `h <= 2` |
| `Button`, `CriticalButton` | its colour token | two bands of height **6**, width `w - 8`, at left `x + 4`, with tops `y + 4` and `y + h - 10` | `w <= 8` or `h < 20` |
| `TextInput` | the face colour of 2.1 | the same two bands | the same |

An unresolved token also emits no check. Every other kind, `StatusIndicator` included, has none.

1. Visit the regions in order (top band first), each row-major. Skip a point inside any non-`Panel`
   node with a different id, and skip an absent pixel. Each remaining pixel is a sample.
2. A sample's delta is the largest absolute difference over the four channels from the expected
   colour. Keep the largest delta; the measured colour is the first sample reaching it, or the
   expected colour if every delta is zero.
3. Fail if there are no samples. Otherwise pass if the largest delta is **at most 1**, else fail.

Payload: the token name (`Theme.Colors.Neutral*0.35` for `TextInput`), the expected and measured
colours, the largest delta and the sample count.

#### 2.6 `trustsc.local/glyph-area-coverage` v1

Version 1; the build runs version 3 (amendment for #190 below; version 2 is the amendment for #72).

Applies to every node for which the caller supplies a glyph count `n`. The `--verify-ui` driver
supplies the number of draw commands in the locale's compiled run, for nodes with a static text key
(`Label`, `Button`, `CriticalButton`).

1. `ink` is the number of present pixels in the node's bounds that are ink against their local
   background. `area = w * h` of the bounds, whether or not all of it is inside the frame.
2. `coverage_ppm = floor(ink * 1_000_000 / area)`, or 0 when `area` is 0.
3. The accepted band, in integer arithmetic with every division rounding down:
   - when `area` or `n` is 0, `min_ppm = max_ppm = 0`;
   - otherwise `side = max(h / 2, 1)`, `min_ink = side * side * n * 5 / 100`,
     `max_ink = side * side * n * 70 / 100`,
     `min_ppm = min(min_ink * 1_000_000 / area, 1_000_000)`, and `max_ppm` the same from `max_ink`,
     then raised to `min_ppm` if lower.
4. Pass if `min_ppm <= coverage_ppm <= max_ppm`. Otherwise fail.

The 5 % and 70 % figures are fractions of an assumed square glyph cell of side `h / 2`, **not** of
the node's area.

Payload: `coverage_ppm`, `min_ppm`, `max_ppm`.

#### 2.7 `trustsc.local/text-contrast` v1

Applies to `Label`, `Button`, `CriticalButton`, `Clock`, `NumericDisplay`, `StatusIndicator` and
`TextInput`.

1. Collect the present pixels of the node's bounds, leaving out the caller's excluded region for the
   node (`--verify-ui` supplies none). Group each by the index of the last `Panel` in node order
   containing it, with "no panel" as a group of its own.
2. If nothing was collected, fail with ratio 100 and the clear colour as both colours, for
   `TextInput` too.
3. Each group's background is its most frequent exact RGBA value. A tie goes to the greatest value
   compared lexicographically as `(r, g, b, a)`. Backgrounds are measured, never taken from tokens.
4. A pixel is *drawn* if it differs at all from its group's background. The ink threshold of 2.1 is
   not used. A `TextInput` with no drawn pixel emits no check.
5. Ratio of two colours: each of red, green and blue becomes `v = byte / 255` in `f64`, linearised
   as `v / 12.92` if `v <= 0.04045`, else `((v + 0.055) / 1.055)^2.4`. Luminance is
   `0.2126 R + 0.7152 G + 0.0722 B`. The ratio times 100 is
   `floor((lighter + 0.05) / (darker + 0.05) * 100)`. Alpha is ignored.
6. Sort the drawn pixels by descending `(ratio, pixel, background)`. Let
   `rank = max(drawn / 10, 8)`, counted from 1, with integer division. The result is the entry at
   that rank, or ratio 100 with the clear colour twice if fewer than `rank` pixels were drawn.
7. Pass if the ratio is **at least 450** (4.50:1). Otherwise fail.

So a pass needs at least `max(drawn / 10, 8)` drawn pixels at 4.50:1 or better. The minimum is
provisional (ADR-016).

Payload: the background and foreground colours of the ranked entry, the ratio and the minimum.

### 3. Why no version 1 predicate maps to a shared rule

- **`ink-in-bounds` and R01** (`extent-equality/1`): R01 requires the ink to equal the golden
  rectangle and fails empty ink. This predicate accepts an inset and passes empty ink.
- **`ink-in-bounds` and R02** (`ink-containment/1`): the final comparison is R02 with margin 0, and
  R02 does not prescribe how ink is segmented, so the threshold of 8 is not by itself a difference.
  The difference is what gets measured: only an 8 pixel window is searched. Content drawn entirely
  beyond it yields "no ink" and passes, where R02 requires all ink to be inside the expanded
  rectangle.
- **`ink-containment` and R02**: it takes node bounds rather than a golden rectangle, sees only an
  8 pixel ring, ignores ink inside other nodes' rectangles, and counts offending pixels instead of
  testing a measured ink rectangle. The window is a search limit, not R02's accepted margin: no ink
  outside the bounds is tolerated unless another node covers it.
- **`raw-image-digest` and R04** (`rgba8-sha256/1`): the bytes and the digest are the same, but R04
  fails when the capture does not contain the whole rectangle. This predicate substitutes zero bytes
  and can therefore pass against a matching baseline. R04 also requires profile, backend and
  configuration identity to match before comparison; here the driver selects a baseline by software
  item, backend directory, locale and node id only. Compiled golden rectangles lie inside the
  surface, so the first difference is not expected in a product run, but the predicate is not R04.
- **`chrome-colour`, `glyph-area-coverage`, `text-contrast`**: there is no such shared rule. R03
  (`tint-composition/1`) judges blends of a tint over a background, which none of them does.

An R04 predicate may later be added as its own observation, or as version 2 of
`raw-image-digest` that fails on a rectangle not wholly inside the frame, with the identity match
handled by whoever supplies the baseline. Either needs the mapping reviewed here.
`arithmetic::roi_digest` refuses a rectangle that is not wholly inside the frame, but it is a
function and not an observation: `raw-image-digest` v1 calls it and still zero-fills what it refuses.

### 4. `NoBaseline` is never a pass; a raw-pixel digest is not portable evidence

`NoBaseline` discharges nothing. `CheckOutcome::is_pass()` stays true for `Pass` alone.

A raw-pixel digest depends on the driver that produced the frame. It is never part of the
deterministic, byte-verified baked evidence and never a cross-backend expectation. It stays a
per-backend baseline as ADR-016 §3 describes: lavapipe only, and committed only by a deliberate
manual step. No baseline file is committed today.

### 5. Shared-rule predicates are added beside the existing checks

Predicates for R01 and R03 (#78) are new checks with their own identities, recorded by amending this
ADR (§7, which finds that only the R03 one computes its rule). They do not replace, rename or alter any check above. Replacing an existing check needs a
reviewed migration that runs both and keeps both results.

### 6. What the report records

Delivered by [#79](https://github.com/Compliatory/TrustSC/issues/79):

- every check outcome carries `observation_profile { id, version }`;
- where a mapping to a shared rule exists, the outcome also carries
  `candidate_profile { profile { id, version }, check { id, version } }` beside it, never instead of
  it;
- one pure function holds the mapping, keyed on the whole local `(id, version)`, so a later version
  never inherits an earlier one's mapping.

Under the table of §1, none of the six existing checks carries a `candidate_profile`.

The identities and the mapping are in `crates/trustsc-ui-verify/src/profile.rs`. The same mapping
selects what the derived evidence envelope holds (`src/envelope.rs`, described in the
[operator guide](../verification/ui-verification.md#shared-evidence-envelope---medui-evidence-out)).

### 7. Ground-based checks (amendment, #78)

| Check (`CheckKind`) | Report `kind` | Profile | Shared rule mapping |
|---|---|---|---|
| `ExtentEquality` | `extent_equality` | `trustsc.local/extent-equality` v1 | none (§7.2) |
| `TintComposition` | `tint_composition` | `trustsc.local/tint-composition` v1 | `tint-composition/1` (R03) |
| `RegionPainted` | `region_painted` | `trustsc.local/region-painted` v1 | none |

The one mapping makes R03 a candidate for `candidate_profile` (§6). It is not a claim of
support for `MEDUI-PROFILE-RENDERED` by the product checks.
The source is `crates/trustsc-ui-verify/src/painted.rs`.

#### 7.1 Common definitions

- **Ground**: one RGBA value per node, supplied by the caller. It is never read from the frame and
  never the tint. `--verify-ui` resolves it in `resolve_ground`
  (`adapters/trustsc-vulkan-winit/src/verify.rs`): the theme colour of the last `Panel`, in node
  order, containing the whole node, else the clear colour. A later `Panel` covering only part of
  the node, or an unresolved panel token, stops the run. Without a supplied ground none of the
  three checks is emitted.
- **Painted**: at least one of the four channels differs from the ground, by any amount. The
  threshold of §2.1 is not used.
- **Region**: every pixel of the rectangle. If the rectangle is not wholly inside the frame, or the
  buffer does not hold all of it, the finding is `region_outside_frame`.
- A check passes exactly when it has no finding.

#### 7.2 `trustsc.local/extent-equality` v1

The rectangle is the golden rectangle. The measured ink is the smallest rectangle holding every
painted pixel **of the region**. Findings, in this order: `region_outside_frame`,
`nothing_painted`, `bounds_differ` (measured ink differs from the golden rectangle in any
coordinate).

Payload: ground, golden rectangle, measured ink or `null`, finding.

**No mapping to R01** (`extent-equality/1`). The final comparison is R01's, but R01 requires an
overflow to fail, and the measurement here looks only inside the golden rectangle: content that
covers the whole rectangle and also spills out of it passes. A content moved by one pixel does
fail, by the inset it leaves. MduX `goldenBounds` measures the same way and records it as R01;
by the rule of §1 this record does not.

Searching a surround would not close the gap with one composed frame. Pixels inside a neighbouring
node's rectangle cannot be attributed, so a spill into an abutting node stays invisible, and a
bounded window misses ink drawn beyond it (the reason given in §3 for `ink-containment`). A mapping
needs an ink measurement independent of the neighbours, for example a capture of the node alone,
as a new version.

#### 7.3 `trustsc.local/tint-composition` v1

The rectangle is the golden rectangle and the tint is the theme byte colour (§2.1) of the golden
reference's colour token. With `n` composites (§7.5), findings in this order:
`no_tint_to_compare` (no token, or one that does not resolve), `region_outside_frame`,
`nothing_painted`, `foreign_colour` (the first painted pixel, row-major, for which
`arithmetic::could_be_blend(pixel, ground, tint, n)` is false), `tint_absent` (no painted pixel
equals the tint in all four channels).

Payload: ground, tint or `null`, composites, the foreign pixel or `null`, finding.

The samples of R03 are the pixels of the region: unpainted ones are the coverage-0 blend, so
leaving them out of the loop changes nothing, and a frame with none painted fails because the tint
is absent. Ground and tint are opaque here, as `could_be_blend` requires. Two cases are stricter
than R03: a pixel that is not opaque is judged on alpha too, and a tint equal to the ground finds
nothing painted.

#### 7.4 `trustsc.local/region-painted` v1

The rectangle is the node's bounds. Findings: `region_outside_frame`, `nothing_painted`. It says
only that something differs from the ground: not what, how much or where. A `TextInput` paints its
own field face, so it passes with no text in it.

Payload: ground, bounds, the first painted pixel (row-major) or `null`, finding.

#### 7.5 Applicability per node kind

`ExtentEquality` needs a golden reference asking for `Bounds`, `TintComposition` one asking for
`ColorHash`. `RegionPainted` needs a capture a scenario drives (`--verify-ui`: scenario step
captures, not the base capture). Changing this table, or a composite count, changes which
obligations exist or their outcome; a changed count is a new version.

| Node kind | `ExtentEquality` | `TintComposition` (composites) | `RegionPainted` |
|---|---|---|---|
| `Button`, `CriticalButton` | yes: the face fills the rectangle | no: face and label are two colours, so label pixels are foreign to a blend of ground and face tint | no: static |
| `Image` | yes: static, and the baked asset's extent is its rectangle | no: no colour token (the compiler refuses `ColorHash`) | no: static |
| `Label` | no: the rectangle is a text budget sized for every locale, larger than any one run's ink | yes (1: glyphs over a solid ground) | no: static |
| `NumericDisplay` | no: dynamic content | no: dynamic content | yes |
| `Clock` | no: dynamic content | no: dynamic content | yes |
| `TextInput` | no: dynamic content | no: dynamic content | yes |
| `SignalTrace`, `VulkanViewport` | no: dynamic content | no: dynamic content | yes |
| `StatusIndicator` | no: dynamic content | no: dynamic content | yes |
| `Panel` | no: no golden reference | no: no golden reference | no |

Amendment for #93: `StatusIndicator` was added to the driven kinds, and on a driven node of a
scenario capture `ColorHash` and `TintComposition` are no longer owed, since the content they would
compare is whatever the scenario produced. The single definition of the driven kinds is
`trustsc_ui_verify::scene_driven`. The arithmetic of no profile changed.

"Driven" is a property of the capture, not of the data: every node of the listed kinds is checked in
every scenario step capture, whether or not that scenario fed its source, so the set of obligations
does not depend on run data. The renderer paints each of these kinds even unfed (a flat trace or
grid, a zero, a field face), so a pass does not show that the scenario exercised the node.

`ExtentEquality` on `Image` requires an asset that paints all four of its edges. One with a margin
that is transparent, or equal to its ground, fails `bounds_differ`; the compiler ties the rectangle
to the asset's size, so the remedy is to crop the asset.

A ground is resolved only for nodes to which one of the three checks can apply.

No kind needs two composites today: no `TintComposition` node is drawn over a tinted field.

Measured on lavapipe for the exclusions, with the checks forced onto every golden node of the two
example screens: every `Label` failed `bounds_differ` (for example `patient-id-caption`, 81x12
painted in a 200x24 rectangle), and `hello-world-label` (a `CriticalButton`) failed
`foreign_colour`. A `Label` golden cannot be tightened to its ink, which differs by locale.

`patient-id-caption` in `neurosense.medui` now asks for `ColorHash`, so that `TintComposition` runs
on a rendered frame: neither example had a static node of an applicable kind asking for it.

## Justification

```json
{
  "justification_id": "JUS-008",
  "standard": "IEC 62304",
  "clause_ref": "IEC 62304:2006 §5.7 Software system testing",
  "rationale": "A rendered check is a system test procedure, and its recorded result is only interpretable if the computation behind its name is known and stable. Giving each predicate an immutable versioned identity, and writing down its arithmetic, lets a report state which test was actually run and stops a later change or a similarly named shared rule from silently reinterpreting earlier results.",
  "evidence_refs": [
    "crates/trustsc-ui-verify/src/checks.rs",
    "crates/trustsc-ui-verify/src/contrast.rs",
    "crates/trustsc-ui-verify/src/painted.rs",
    "crates/trustsc-ui-verify/src/lib.rs",
    "docs/adr/ADR-016-automated-ui-verification-and-manual-generation.md"
  ]
}
```

This is engineering traceability, not a certification or validation claim.

## Known limits of version 1

The limits of the ground-based checks are stated in §7. For the six checks of §2, recording the arithmetic shows where a check is weaker than its name suggests. Version 1 records
these as they are; changing any of them is a new version. The first limit below is removed by
`ink-containment` version 2 (amendment for #170).

- `ink-containment` v1 ignores every pixel inside another node's rectangle, `Panel` underlays included.
  A node surrounded by a panel therefore cannot fail it for ink spilling onto that panel, which
  narrows the no-overflow argument of ADR-016 §2.
- `ink-in-bounds` passes a node that drew nothing.
- `raw-image-digest` zero-fills pixels outside the frame.
- `text-contrast` uses a platform `powf`; a ratio exactly on a rounding boundary could differ between
  platforms.

Amendment of 2026-12-04 (#106), replacing the ground resolution of §7.1: a ground now exists only
where `trustsc_ui_verify::uniform_ground` gives one
([ADR-029](ADR-029-nested-containers-column-grid-overlay.md) §8): every earlier node overlapping the
node is a `Panel`, the last of them contains it, and no later node overlaps it. Without one, none of
the three checks is owed or emitted, and the run no longer stops. For every screen compiled before,
the ground is the same. No predicate changed.

Amendment of 2026-12-04 (#107), `trustsc.local/chrome-colour` version 2. It is version 1 (§2.5) with
one more exclusion in step 1: when the node is a `Panel`, a point inside any `Panel` that comes later
in node order is skipped. A later panel is painted over an earlier one, so version 1 failed every
outer container background that holds another background
([ADR-029](ADR-029-nested-containers-column-grid-overlay.md) §7). Where no later panel overlaps a
panel the two versions measure the same pixels. A panel wholly covered has no sample and fails, as
before.

Amendment for #72, `trustsc.local/glyph-area-coverage` version 2. It is version 1 (§2.6) with one
more input and one changed term:

- **Line count** `l`: the number of lines of the node's baked run, supplied by the caller
  (`FrameExpectations::with_line_count`), 1 when none is supplied and 1 when 0 is supplied.
  `--verify-ui` supplies the line count of the locale's run
  (`TextPackage::measure_run`).
- In step 3, `side = max((h / l) / 2, 1)`, both divisions rounding down. The lines share the height,
  so the assumed glyph cell is half of one line's share of it.

Everything else is version 1: applicability, ink segmentation, `n`, `coverage_ppm`, the 5 % and 70 %
figures, the zero cases, the pass rule and the payload.

With `l = 1`, version 2 computes the same payload and outcome as version 1. Every `text_presence`
outcome is nevertheless recorded as version 2. The identity names the arithmetic the build runs, as
for `chrome-colour`, not the branch the data took: the line count differs between locales and comes
from the text package, while the committed obligations are enumerated from the compiled screen. A
one-line result recorded as version 1 keeps its meaning.

[#109](https://github.com/Compliatory/TrustSC/issues/109) introduced the line count without a new
version. A `text_presence` result of a run of more than one line, produced by a build between that
change and this amendment, is labelled version 1 but was computed as version 2.

Amendment for #170, `trustsc.local/ink-containment` version 2. It is version 1 (§2.3) with step 2
replaced by:

2. Count each present pixel of the region that is outside the node's bounds, is not inside the
   bounds of any **non-`Panel`** node with a different id, and is ink against its local background
   (§2.1). Outside those bounds the local background is the colour of the last `Panel`, in node
   order, that contains the point and whose token resolves, else the clear colour.

Applicability, the 8 pixel window, the ink threshold, the pass rule and the payload are version 1.
Version 2 counts every pixel version 1 counts, since a pixel outside every other node lies on no
panel and is compared with the clear colour as before. A version 2 pass is therefore also a version 1
pass on the same inputs, so version 1 is not run beside it. A version 1 result keeps the meaning of
§2.3.

A node alone is not captured: the compiled screen already says which colour a panel paints, and
other content is left out by its rectangle. This leaves these limits:

- ink inside the rectangle of another non-`Panel` node is still ignored, so a spill into an abutting
  node is invisible;
- ink beyond the 8 pixel window is not seen;
- ink within 8 of the panel's colour is not ink;
- a neighbour's own ink drawn outside the neighbour's rectangle is counted against this node too,
  now on a panel as it already was on the clear colour.

Version 2 maps to no shared rule, for the reasons of §3 other than the ignored panels.

### Audit of every predicate against its published definition (#72)

The sources of every check were compared with the text of this record, over all changes since it was
first written.

| Profile | Changes to what is computed | Recorded as |
|---|---|---|
| `ink-in-bounds` v1 | none | |
| `ink-containment` v1 | none | |
| `raw-image-digest` v1 | The bytes are now hashed through `arithmetic::roi_digest` and an incremental SHA-256 (#74); same bytes, zero fill included, same digest. Not owed on driven nodes of scenario captures (#93). | §3, §7.5 amendment for #93 |
| `chrome-colour` | Later panels are no longer sampled (#107). | version 2 |
| `glyph-area-coverage` | Line count (#109). | version 2, above; was unrecorded |
| `text-contrast` v1 | none | |
| `extent-equality`, `tint-composition`, `region-painted` v1 | Their arithmetic is unchanged since #78. Where they are owed changed: `StatusIndicator` joined the driven kinds (#93), and a ground exists only where it is uniform (#106). | §7.5 and resolution amendments |

Two related changes are outside the profiles. The committed `verification.json` reports
`not_claimed`, not `held`, for a ground-classifying check that did not fail on a node without a
uniform ground ([ADR-029](ADR-029-nested-containers-column-grid-overlay.md) §8): the check outcome
and its profile are unchanged, and no screen compiled before #106 has such a node. Changes to the
renderer and to compiled node order change inputs of the predicates (§1), not their arithmetic.

Amendment for #189, `trustsc.local/ink-in-bounds` version 2. It is version 1 (§2.2) with step 2
replaced by:

2. Take every present pixel of the region that is ink against its local background, except a pixel
   that is outside the golden rectangle and inside the bounds of any **non-`Panel`** node with an id
   other than the golden reference's.

Applicability, the 8 pixel window, the ink threshold, the pass rule and the payload fields are
version 1; the measured ink rectangle no longer covers the skipped pixels. Version 1 counted the ink
of an abutting node as the golden node's own and failed a correct control. The exclusion is that of
`ink-containment` version 2.

On the same inputs every version 1 pass is a version 2 pass, but not the reverse: unlike for
`ink-containment`, version 2 is the weaker test, and a version 2 pass says nothing about what version
1 would have found. Version 1 is not run beside it, because its failures on abutting nodes cannot be
told from real ones. A version 1 result keeps the meaning of §2.2. These are the limits:

- ink the golden node draws inside the rectangle of another non-`Panel` node is not seen, so an
  overflow into an abutting node passes;
- for the same reason, content displaced towards an abutting node passes: what stays in the golden
  rectangle looks like an inset, and what left it is skipped. For `Button`, `CriticalButton` and
  `Image`, where `extent-equality` is owed (§7.5, and only with a uniform ground), the inset left
  behind fails that check; a larger-than-rectangle spill fails neither;
- a golden node surrounded on all sides by content nodes can only fail on pixels no node holds, and
  has none if the surround covers the window;
- ink beyond the 8 pixel window is not seen, and a node that drew nothing passes (both as in
  version 1);
- a neighbour's own ink drawn outside the neighbour's rectangle is still counted against this node.

Attributing the skipped pixels needs an ink measurement independent of the neighbours, for example a
capture of the node alone, as a further version. Version 2 maps to no shared rule.

Amendment for #190, `trustsc.local/glyph-area-coverage` version 3. It replaces step 3 of §2.6 and
the glyph and line counts of versions 1 and 2. The band is derived from the coverage baked for the
node's run, not from the node's size.

- **Input**, supplied by the caller (`FrameExpectations::with_run_ink`; `--verify-ui` takes it from
  `TextPackage::run_ink` on the locale's run of the approved package). The glyphs of the run are
  placed at their compiled offsets, one atlas texel per pixel. A pixel several glyphs cover takes the
  largest of their coverages. `visible` is the number of pixels with coverage **at least 64** of 255;
  `painted` is the number with coverage above 0. A node for which no run ink is supplied has no check.
- **Band**, in pixels: `min_ink = max(visible, 1)`, `max_ink = painted`.
- **Pass** if `min_ink <= ink <= max_ink`, where `ink` is that of step 1, unchanged. Otherwise fail.
- **Payload**: the same three fields. `coverage_ppm` is step 2, and `expected_min_ppm` and
  `expected_max_ppm` are `floor(pixels * 1_000_000 / area)` of `min_ink` and `max_ink` (0 when
  `area` is 0). The outcome compares pixel counts, not these rounded figures.

Applicability and ink segmentation are those of version 1. Versions 1 and 2 assumed a glyph cell of
half the box height (per line), so correct 16 px text in a 72 px box fell below the minimum. A
version 1 or 2 result keeps its meaning. Version 3 is not run beside them. It maps to no shared
rule. MduX's check of the same purpose compares coverage pixel by pixel; this one does not.

Neither version contains the other. Version 3 passes the tall boxes versions 1 and 2 failed, and its
band is much narrower: on the 36 pairs of text node and locale of `hello_world`,
`class_c_monitor` and `endoscope_monitor` drawn on lavapipe, `ink` lay between 83 % and
97 % of `painted` and `visible` between 71 % and 84 %. On the 38 runs of the standard package drawn
from their atlas (`tests/text_presence_baked_runs.rs`), blank, the first half of the glyphs, every
second pixel, a one pixel heavier face, filled boxes and outline boxes in place of the glyphs all
fail. These are the limits:

- only the **number** of ink pixels is compared, never their position or shape. Another string, other
  glyphs or any other drawing with a count inside the band passes (some pairs of approved strings do);
- the band has a width: ink amounting to the difference between the drawn count and `visible` (up to
  about a quarter of the run's ink) can be missing without a failure, so a lost glyph or two of a
  longer string can pass; likewise some ink can be added up to `painted`;
- text anywhere inside the node's bounds passes, displaced or not;
- the expectation comes from the package. A package that bakes wrong glyphs (a missing-glyph box
  included) is expected as baked;
- text whose strongest channel differs from its background by less than about 34 of 255 can fail:
  a pixel at coverage 64 then no longer counts as ink. Version 2 accepted some such text;
- the node must hold the run's ink and nothing else that differs from the local background, texel
  for texel. A scaled or differently filtered rendering needs another version.

## Amendment of 2026-12-05 (#185)

This record stays Proposed. No predicate changes.

### Two published identities that were not recorded

`profile.rs` also publishes the identities of the two scenario obligations of
[#93](https://github.com/Compliatory/TrustSC/issues/93). Neither observes pixels by itself, neither
maps to a shared rule, and both are immutable under §1 from this record on.

- **`trustsc.local/scenario-binding` version 1.** One outcome per `expect_text`, `expect_status` or
  `expect_number` step of a scenario, per requested scope. The replay first settles a pending update,
  then reads the value `FrameInputs` holds for the source. It passes when a value is present and
  equals the expected one (exact string or integer equality). A step refused because it needs an
  update after the application requested a stop fails.
- **`trustsc.local/scenario-capture` version 1.** One outcome per capture marker of a scenario, per
  requested scope. A pass records that the marker was reached and that its frame was drawn, read back,
  written out and handed to the frame checks. It says nothing about the pixels: those checks are
  separate obligations with their own profiles. No failing outcome is recorded: a marker that is not
  reached leaves its obligation without an outcome, and a frame that cannot be drawn or written ends
  the run with an error.

### Which section is current

The body keeps superseded descriptions, and some amendments sit under "Known limits". Read:

| Subject | Current text |
|---|---|
| `ink-in-bounds` | §2.2 as replaced in step 2 by the amendment for #189 (version 2) |
| `raw-image-digest`, `text-contrast` | §2.4, §2.7, version 1 |
| `ink-containment` | §2.3 as replaced in step 2 by the amendment for #170 (version 2) |
| `chrome-colour` | §2.5 with the amendment of #107 (version 2) |
| `glyph-area-coverage` | §2.6 with step 3 and its inputs replaced by the amendment for #190 (version 3) |
| `extent-equality`, `tint-composition`, `region-painted` | §7.2 to §7.4, version 1 |
| Ground resolution | the amendment of #106, replacing that of §7.1 |
| Applicability | §7.5 with the amendment for #93, and the grounds of #106 |

### Identity and description are not adequacy

The recorded predicates have known defects that fail correct screens:
[#189](https://github.com/Compliatory/TrustSC/issues/189) (`ink-in-bounds` counts a neighbour's
ink), [#190](https://github.com/Compliatory/TrustSC/issues/190) (the coverage band follows the box
height) and [#191](https://github.com/Compliatory/TrustSC/issues/191) (label colour against some
faces). `ink-in-bounds` also passes an empty node and `raw-image-digest` zero-fills outside the
frame. Following the review, the record describes the published versions as they are and each defect
is fixed by a new version, not by editing one; acceptance of this record, when given, covers the
identity and description of the predicates, **not their adequacy**.

Since then, #189 is addressed by `ink-in-bounds` version 2 (amendment for #189 above), with the
limits recorded there. #190 is addressed by `glyph-area-coverage` version 3 (amendment for #190
above), with the limits recorded there.

### Left open

- Whether a change of **applicability** needs a new version. §7.5 says applicability decides which
  obligations exist or their outcome, then requires a new version for a changed composite count only,
  and #93 and #106 changed applicability without one. Either applicability is outside the identity,
  and is recorded by the obligations of the verification files, or it is versioned. Not decided.
- The 4.5:1 contrast minimum stays provisional: whether to accept it as such or to obtain the domain
  review first is not decided.

### Amendment for #188: no compiled screen owes `tint-composition`

This record stays Proposed. No predicate, version, mapping or applicability rule changes.
`TintComposition` applies to `Label` only and needs a golden reference asking for `ColorHash`, which
only `@safety_critical` adds. A `Label` takes no `requirement`, so the compiler now refuses the
annotation on it (`MEDUI-E070`, as the shared component model and MduX require). The check and its
R03 mapping are therefore reachable only from a hand-built screen package, and the sentence of §7
saying that `patient-id-caption` asks for `ColorHash` no longer holds. No committed screen yields a
shared evidence envelope, and none of the rendered runs exercises `tint-composition`; its arithmetic
keeps its synthetic-frame tests (`crates/trustsc-ui-verify/src/painted/tests.rs`). Restoring an
obligation needs a new decision: another applicability or mapping (with a new version where this
record requires one), or a change of the shared contract.

## Alternatives considered

- **Record version 1 for one-line text and version 2 for the rest.** Rejected: the identity of an
  obligation would depend on locale data that its enumeration from the compiled screen does not have.
- **Reuse the check names as identities.** Rejected: the names already mean different things in the
  shared rules and in MduX.
- **One profile id for the whole engine.** Rejected: a change to one predicate would re-identify the
  results of all the others.
- **Change the checks to match the shared rules.** Rejected: it would reinterpret existing results,
  and removing the vacuous or window-limited cases is a behaviour change that needs its own review.
- **Map `raw-image-digest` to R04 on the strength of the equal digest.** Rejected: see §3.

## Consequences

- Every later change to a predicate has a visible cost: a new version and an amendment here.
- Derived shared evidence (#79) cannot be built from the six checks of §1; it uses the predicate
  of §7 for R03, and needs a separate decision for R01, R02 and R04.
- `trustsc.local/*` ids will need a reviewed migration if shared identifiers ever cover these
  observations.

## References

- ADR-016 (automated UI verification and manual generation)
- [Operator guide](../verification/ui-verification.md)
- MduX [ADR-016: locally versioned observation profiles](https://github.com/ambroise-leclerc/MduX/blob/83eab2d9e6e5626419f651c582b08140284b519b/docs/adr/ADR-016-locally-versioned-observation-profiles.md)
