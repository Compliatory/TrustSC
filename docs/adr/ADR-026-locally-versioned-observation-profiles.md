# ADR-026: Locally versioned observation profiles for the rendered checks

## Status

Proposed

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

This ADR changes no code. It describes `crates/trustsc-ui-verify` as it stands.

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
| `GoldenBounds` | `golden_bounds` | `trustsc.local/ink-in-bounds` v1 | none |
| `InkContainment` | `ink_containment` | `trustsc.local/ink-containment` v1 | none |
| `ColorHash` | `color_hash` | `trustsc.local/raw-image-digest` v1 | none |
| `ChromeColor` | `chrome_color` | `trustsc.local/chrome-colour` v1 | none |
| `TextPresence` | `text_presence` | `trustsc.local/glyph-area-coverage` v1 | none |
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

Applies to each golden reference whose `cv_checks` include `Bounds`.

1. The search region is the golden rectangle expanded by **8** and clamped to the frame.
2. Take every present pixel of the region that is ink against its local background. Pixels belonging
   to a neighbouring node are not excluded.
3. The measured ink is the smallest rectangle holding all of them, or nothing.
4. Pass if there is no ink, or the golden rectangle contains the measured ink. Otherwise fail.

Payload: the golden rectangle, the measured ink rectangle or `null`, and the `contained` flag.

#### 2.3 `trustsc.local/ink-containment` v1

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
ADR. They do not replace, rename or alter any check above. Replacing an existing check needs a
reviewed migration that runs both and keeps both results.

### 6. What the report records

Delivered by #79, not by this ADR:

- every check outcome carries `observation_profile { id, version }`;
- where a mapping to a shared rule exists, the outcome also carries
  `candidate_profile { profile { id, version }, check { id, version } }` beside it, never instead of
  it;
- one pure function holds the mapping, keyed on the whole local `(id, version)`, so a later version
  never inherits an earlier one's mapping.

Under the table of §1, none of the six existing checks carries a `candidate_profile`.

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
    "crates/trustsc-ui-verify/src/lib.rs",
    "docs/adr/ADR-016-automated-ui-verification-and-manual-generation.md"
  ]
}
```

This is engineering traceability, not a certification or validation claim.

## Known limits of version 1

Recording the arithmetic shows where a check is weaker than its name suggests. Version 1 records
these as they are; changing any of them is a new version.

- `ink-containment` ignores every pixel inside another node's rectangle, `Panel` underlays included.
  A node surrounded by a panel therefore cannot fail it for ink spilling onto that panel, which
  narrows the no-overflow argument of ADR-016 §2.
- `ink-in-bounds` passes a node that drew nothing.
- `raw-image-digest` zero-fills pixels outside the frame.
- `text-contrast` uses a platform `powf`; a ratio exactly on a rounding boundary could differ between
  platforms.

## Alternatives considered

- **Reuse the check names as identities.** Rejected: the names already mean different things in the
  shared rules and in MduX.
- **One profile id for the whole engine.** Rejected: a change to one predicate would re-identify the
  results of all the others.
- **Change the checks to match the shared rules.** Rejected: it would reinterpret existing results,
  and removing the vacuous or window-limited cases is a behaviour change that needs its own review.
- **Map `raw-image-digest` to R04 on the strength of the equal digest.** Rejected: see §3.

## Consequences

- Every later change to a predicate has a visible cost: a new version and an amendment here.
- Derived shared evidence (#79) cannot be built from the existing checks; it depends on the
  predicates #78 adds, and on a separate decision for R02 and R04.
- `trustsc.local/*` ids will need a reviewed migration if shared identifiers ever cover these
  observations.

## References

- ADR-016 (automated UI verification and manual generation)
- [Operator guide](../verification/ui-verification.md)
- MduX [ADR-016: locally versioned observation profiles](https://github.com/ambroise-leclerc/MduX/blob/83eab2d9e6e5626419f651c582b08140284b519b/docs/adr/ADR-016-locally-versioned-observation-profiles.md)
