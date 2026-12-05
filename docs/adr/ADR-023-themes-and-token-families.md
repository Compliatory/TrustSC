# ADR-023: Multiple baked themes and token families beyond colour

## Status

Accepted by the TrustSC maintainer on 2026-12-03.

Nothing described here is implemented yet: until it is, the code behaves as ADR-014 describes.
Acceptance fixes the shape for TrustSC. It does not record a domain review, which palette and
typography choices still need before they are relied on for clinical values, nor agreement by MduX
(Compliatory/MduX#398) or by the shared MedUI contract (Compliatory/MedUI#31). A change requested
by either is made by amending this record. The open questions below remain to be settled before the
parts they affect are implemented. This record makes no certification or conformance claim.

Amendment (2026-12-04): the screen digest of §1 is implemented, so the statement above no longer
covers it. TrustSC's encoding is defined in
[build integration](../dsl/build-integration.md#compiled-screen-package-and-digest).

Amendment (2026-12-05, [#191](https://github.com/Compliatory/TrustSC/issues/191)): a button's
`color:` is its face, so its label cannot take that token as §4 words it for button text. Until a
theme carries label colours, the label is the fixed pair of the face
([component dictionary](../dsl/component-dictionary.md#button)). The near-white of those pairs and
of undeclared text is `OVERLAY_TEXT_COLOR`, still not a theme token. A theme that changes face or
text colours has to carry, or be refused against, these pairs.

## Context

ADR-014 gives TrustSC one table, `THEME_COLORS`, of eight colour tokens. MduX documents its own
table as reproducing it entry for entry, so a change must be agreed in both projects for one
`.medui` screen to keep meaning the same thing in both. MduX#398 asks for token families beyond
colour and for several themes per product, selected at run time.

Two facts about today's rendering constrain any answer:

- **Not every visible colour is a token.** The frame clear colour is an adapter constant, and glyphs
  are drawn with one hard-coded near-white overlay colour; ADR-014 §4 deferred text tint
  resolution. A light theme is therefore impossible today, and a `color:` on a `Label` has no
  effect on screen.
- **Geometry is proved at build time.** Layout, containment, overlap and per-locale text budgets
  (ADR-010, ADR-014) are checked once, against fixed font packages. Anything a theme could change
  that moves or resizes content would need all of it proved again per theme.

## Decision

### 1. A theme is a baked package, selected at run time from a closed set

A theme is ADR-007 evidence: authored recipe → host baker → committed
`generated/themes/<product>/<theme>/{package.json,report.json}` → CI byte comparison. It is data,
not a compile-time constant table.

- **Closed set and indices**, fixed here and never reassigned or reused:

  | Index | Name |
  |---|---|
  | 0 | `Default` |
  | 1 | `Light` |
  | 2 | `Dark` |
  | 3 | `HighContrast` |
  | 4 | `Night` |

  A product ships a subset that always includes `Default`. Indices belong to the names, not to the
  product's subset. Adding a name is a contract change in MedUI first.
- **Identity**: the pair (theme name, SHA-256 of the canonical package bytes).
- **Binding to screens**: a `.medui` screen refers to tokens only and never names a theme. A theme
  package lists the digest of every compiled screen it was verified against. The dependency points
  from theme to screen, so compiling a screen never depends on which themes exist.
- **Screen digest**: SHA-256 over a canonical encoding of the compiled screen: screen id, surface
  extent, then every node and golden reference in order with all their fields. The encoding is
  local to each implementation, because the compiled representations differ; what is shared is
  *what* it covers. Defining TrustSC's encoding is part of implementing this record.

### 2. Themes vary appearance, never geometry

Token families split in two:

| Family | May differ between themes | Why |
|---|---|---|
| Colour | yes | appearance only |
| Radius | yes | drawn inside the node's bounds |
| Stroke width | yes | drawn inside the node's bounds; high-contrast modes need it |
| Typography | **no**, one set per product | changes text extents, hence ADR-010 budgets |
| Spacing | **no**, one set per product | changes layout, hence goldens and the screen digest |

So one compiled screen, one layout proof and one set of golden *geometry* serve every theme. A
product needing larger text for one mode authors a second screen; per-theme layout is out of scope.

Radius and stroke must be drawn entirely within the node bounds, and a stroke may not reduce the
content box that budgets were computed against. The space is reserved from a product-wide,
theme-invariant **stroke ceiling**, one `Theme.Stroke` step declared with the product's typography
and spacing: screen compilation reserves the ceiling for every element that declares a stroke,
whatever themes exist, and a theme whose stroke values exceed it is refused at bake time. Adding a
theme therefore never recompiles a screen; raising the ceiling is a product change that does, with
new layout proofs and digests.

### 3. Vocabulary

Existing literal values (`spacing: 8px`) and existing colour tokens keep their meaning. Every name
below is new except the eight colour tokens.

**Colour**, `Theme.Colors.<Token>`, value RGBA with straight alpha: `TopbarBackground`, `Title`,
`ScoreDigits`, `Nominal`, `Alert`, `Fault`, `Neutral`, `PrimaryAction`, plus two that make themes
possible at all:

- `Background`: the frame clear colour;
- `Text`: the colour of text that declares no other.

**Typography**, `Theme.Typography.<Role>`, value (font package id, pixel size, weight 100–900):

| Role | TrustSC default |
|---|---|
| `Body` | `roboto-regular-16px`, 16, 400 |
| `Numeric` | `roboto-display-48px`, 48, 400 |
| `NumericLarge` | `roboto-display-160px`, 160, 400 |

The size and weight must match the named baked package; no run-time scaling or synthetic weight.

**Spacing**, `Theme.Spacing.<Step>`, value in pixels: `None` 0, `XSmall` 4, `Small` 8, `Medium` 16,
`Large` 24, `XLarge` 32.

**Radius**, `Theme.Radius.<Step>`, value in pixels: `None` 0, `Small` 4, `Medium` 8, `Large` 16.

**Stroke width**, `Theme.Stroke.<Step>`, value in pixels: `None` 0, `Thin` 1, `Medium` 2,
`Thick` 4.

Every theme package defines every token of its varying families: there is no inheritance and no
fallback to `Default` for a missing entry.

### 4. What `Default` is

`Default` keeps the eight `THEME_COLORS` entries byte for byte. `Background` takes today's clear
colour (`[0.12, 0.18, 0.35, 1.0]`) and `Text` today's overlay colour (`[0.97, 0.98, 1.0, 1.0]`).
Radius and stroke are `None` wherever a screen declares nothing. Existing screens therefore render
unchanged under `Default`.

Honouring `color:` on text is a visible change: `Label` and button text that declares a token is
drawn white today and would take the token's colour. It must land as its own reviewed step, with
regenerated golden and manual evidence, not as a side effect of introducing themes.

### 5. Refusal rules

All fail closed, with a typed error and no substitution:

| Condition | When |
|---|---|
| theme index outside the closed set | selection |
| index in the set but not shipped by the product | selection |
| package bytes do not match their recorded digest | load |
| a token of a varying family is missing, duplicated or unknown | bake and load |
| a theme stroke value exceeds the product's stroke ceiling | bake and load |
| the loaded screen's digest is not listed by the package | load |

All shipped themes are validated at startup, so selecting one at run time is a switch between
already-validated tables, without allocation or object creation (ADR-013), taking effect on a frame
boundary: no frame mixes two themes. A refused selection leaves the current theme in place and is
reported to the application and the audit trail; it never silently becomes `Default`.

### 6. Verification

- `--verify-ui` runs per (locale, theme), and reports name the theme and its digest. `ColorHash`
  baselines become per (locale, theme).
- The bake refuses a theme in which `Nominal`, `Alert` and `Fault` are not pairwise distinct or in
  which a text colour does not reach a minimum contrast against its background. The numeric
  thresholds are for the domain review to set and are deliberately not proposed here.
- Colour alone must not carry a state: status indicators keep their per-state approved text.

## Proposal to the shared MedUI contract

Submitted as Compliatory/MedUI#31; not yet agreed.

For Compliatory/MedUI: add the `Theme.Typography`, `Theme.Spacing`, `Theme.Radius` and
`Theme.Stroke` domains, the `Background` and `Text` colour tokens, the closed theme names and
indices of §1, the invariance rule of §2 and the refusal conditions of §5 with diagnostic codes for
the compile-time ones. This changes accepted semantics, so under MedUI's versioning rules it needs
at least a minor release: the first one after the current 0.3 line, subject to the MedUI
maintainers. Token *values* stay product data; only names, value forms and refusal behaviour are
contractual.

## Open questions for review

1. Is a theme-invariant typography acceptable for a night mode, or is a per-theme weight needed
   (which would require budgets to be proved for every weight)?
2. Are five theme names enough, and is `Default` the right name for the existing palette?
3. Minimum contrast figures, and whether colour-vision-deficiency checks belong in the bake.
4. Must a theme change be a recorded audit event on the device?

## Consequences

- MduX#398 has a shape to implement against.
- Implementation needs, in order: text tint resolution and the two new colour tokens; the screen
  digest; the theme schema and baker; run-time selection; per-theme verification; then the other
  token families.
- Committed evidence and CI time grow with the number of themes.

## References

- ADR-007 (evidence ownership), ADR-010 (text budgets), ADR-013 (bounded realtime)
- ADR-014 (theme table; this record supersedes its §4 as each part is implemented)
- ADR-016 (rendered-truth verification)
- Compliatory/TrustSC#54, Compliatory/MduX#398
