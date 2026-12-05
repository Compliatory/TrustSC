# ADR-004: Unicode, localization, and fallback policy

## Status

Accepted

## Context

The product needs full Unicode, shaping, and bidi coverage for approved/localized strings, but the safety-critical runtime must remain deterministic and bounded.

## Decision

- Full Unicode support is provided by the **offline** pipeline.
- Every shipped locale must declare its approved strings and required glyph coverage.
- Fallback fonts are permitted only when they are:
  - listed in the manifest
  - hash-pinned
  - coverage-verified
  - selected by deterministic priority order
- Uncovered code points are compilation errors, not runtime warnings.
- Runtime-provided arbitrary Unicode strings are out of scope for the safety-critical runtime.

Dynamic runtime text is limited to bounded numeric tokens inserted into approved templates.

## Consequences

- Localization review moves into the authoring process, where it can be audited and reproduced.
- There is no silent degradation path for missing glyphs or fallback selection.
- The runtime claim stays honest: it renders approved packages, not arbitrary Unicode input.

## Amendment (2026-12-04): approved locales and repertoire

**Approved set.** The standard 16 px package declares `en-US`, `fr-FR`, `vi-VN` and `ru-RU`.
"Approved" here means that the package bytes are baked, digest-bound and verified for that locale.
It does not mean the wording is fit for an operator: **every `vi-VN` and `ru-RU` string is an
engineering placeholder that no native reader or domain expert has reviewed, and neither locale is
approved for clinical use.** The display packages (48 px and 160 px) stay `en-US`: they hold only
digits, which these locales write the same way, and screens approve them without a locale.

**Repertoire.** The recipe declares its character set as `[[charset]]` ranges, taken from the
reference recipe: U+0020..U+007E, U+00AB..U+00FF, U+0100..U+017F, U+01A0..U+01A1,
U+01AF..U+01B0, U+0218..U+021B, U+1EA0..U+1EF9, Greek U+0386, U+0388..U+038A, U+038C,
U+038E..U+03A1, U+03A3..U+03CE, and Cyrillic U+0400..U+045F, U+0490..U+0491. U+00A0..U+00AA are left
out as the reference leaves them out. Every code point of the set is rasterised into the atlas
(573 glyphs, 256 x 385 pixels).

**Shaping limit.** Shaping stays identity shaping, with no GSUB or GPOS positioning, so Vietnamese
is written with precomposed letters. The baker refuses an approved string or glyph set that holds a
combining mark (`CombiningMark`), is not in Normalization Form C (`NotNfc`), uses a code point
outside the declared set (`OutsideCharset`) or one the font does not map (`NotInFont`), naming the
key, locale and code point. A malformed range is `CharsetMalformed`. The mark and NFC tests use the
`unicode-normalization` crate, in the host tool only (SOUP register); its Unicode tables are its
own version, not the `unicode_version` recorded by the recipe. No governed crate gains a
dependency.


**Pointer (2026-12-04).** [ADR-030](ADR-030-script-support-and-locale-approval.md) (Accepted as direction only, 2026-12-05) states
which scripts need shaping and where it happens, what stays refused, and the evidence a locale
approval needs. Its "approved for a locale" is stricter than the approved set above.
