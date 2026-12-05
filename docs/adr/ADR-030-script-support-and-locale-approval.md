# ADR-030: Script support beyond identity shaping, and what approving a locale requires

## Status

Accepted as direction only (2026-12-05, maintainer decision, #185), following the
[review](../governance/proposed-adr-review-025-031.md). Amends
[ADR-004](ADR-004-unicode-localization-and-fallback-policy.md). Nothing here is implemented; no code
and no dependency changes with this record.

**Accepted:** decisions 1 and 3 to 7 bind later work. They claim nothing about the software today.

**Not accepted, or not covered by this acceptance:**

- **Decision 2, who writes the shaper, is deferred.** Neither option is chosen, the recommendation of
  `harfrust` included. This acceptance permits no new dependency and no shaper implementation to rely
  on either choice. No date or trigger is set; Tier 1 `GPOS` positioning will need the choice.
- **No implementation, script support or locale approval.** No locale is approved by it.
- **No requirement of decision 7 is thereby met.** X1, X3, X4 and X5 are still refused only in part
  or not at all, and no issue is filed for that follow-up.
- The locale coverage matrix of decision 8 is not built and has no issue.
- Decision 5 stands as written, voiding an approval on any change of a named digest. Whether to void
  per string instead is left open and would take an amendment.
- The review sheets of #184 review strings, not the fixture corpus of L4, so a completed #184 review
  does not by itself satisfy L5. Whether to reword L5 is left open.

Advice carried from the review, not a decision: apply the position-rounding rule of decision 4 before
commissioning reviews that must survive it, because it re-bakes every package.

## Context

[ADR-001](ADR-001-safety-critical-text-rendering-architecture.md),
[ADR-002](ADR-002-reproducible-font-asset-pipeline.md) and ADR-004 place shaping and bidirectional
resolution offline. Neither is implemented. What `tools/trustsc-font-baker` does today:

- one code point to one glyph through `cmap`, advanced by `hmtx`; each advance is scaled in
  floating point and rounded to whole pixels, then accumulated;
- pair kerning from a legacy `kern` table only. The approved Roboto face has none, so nothing is
  kerned. Its `GSUB`, `GPOS` and `GDEF` tables are not applied, and their presence is not refused;
- a string declared `direction = "rtl"` is refused. So are a combining mark (`CombiningMark`), text
  not in Normalization Form C (`NotNfc`), a code point outside a declared `[[charset]]`
  (`OutsideCharset`) and a code point the font does not map (`NotInFont`).

Two limits of those refusals matter here. The right-to-left refusal reads the **declared** direction,
and the charset refusal applies only to a recipe that declares a charset. A recipe with no
`[[charset]]` and a font that maps Hebrew or a Thai base letter would bake such text, declared
`ltr`, and draw it wrong. No committed recipe does this, and no check forbids it. Nor does anything
refuse a font with CFF outlines or variation tables.

The sibling project MduX proposes its position in
[its ADR-028](https://github.com/ambroise-leclerc/MduX/blob/83eab2d9e6e5626419f651c582b08140284b519b/docs/adr/ADR-028-script-support-shaping-in-the-baker.md):
shaping written in the host baker, no shaping library, the device boundary unchanged, and a defined
evidence list for approving a locale. The two projects share the `.medui` language and will share
locales, so TrustSC records its own position here (decision 9 summarises the differences).

## Decision

### 1. Shaping happens on the host

Shaping, bidirectional resolution and line breaking run in `tools/trustsc-font-baker`, with the
deterministic data model and atlas assembly it already takes from `crates/trustsc-text-authoring`.
The device never shapes: a text package carries positioned glyph runs and the runtime draws them.

The `trustsc` facade depends on `trustsc-text-authoring` and re-exports from it, so that crate is in
a device build's dependency graph. **No shaping, bidirectional or font-parsing dependency may be
added to it or to any other crate under `crates/`.** Code that needs one lives in the baker; the
governed authoring crate receives glyph identifiers and integer positions.

Dynamic readings remain digit patterns that never pass through shaping or the bidirectional
algorithm. In a right-to-left locale a reading is a left-to-right isolate whose position the build
computed. A text package gains glyphs that have no code point (joining forms, conjuncts) and may
need a vertical offset per placed glyph for marks; any such record change is a schema version change
with a re-bake, decided when it is made.

### 2. Own shaper or reviewed crate: open, for the maintainer

[ADR-005](ADR-005-pure-rust-project-boundary-and-dependency-policy.md) lets `tools/` use reviewed,
pinned third-party crates with a SOUP entry, and pure-Rust shapers exist. Two options:

- **A. Own implementation** in the baker of the closed feature list of decision 3, as MduX proposes.
- **B. A reviewed shaping crate**, host-only. The candidate is
  [`harfrust`](https://github.com/harfbuzz/harfrust) (MIT; 0.16.2 when this was written, matching
  HarfBuzz 15.2.0 with documented gaps), maintained under the HarfBuzz organisation. Its
  predecessor `rustybuzz` is archived and is not a candidate. A shaper does not resolve
  bidirectional text, break lines or rasterise: UAX #9 and UAX #14 are separate code or crates
  under either option.

| Criterion | A. Own implementation | B. Reviewed crate |
|---|---|---|
| Determinism across host platforms | Follows from decision 4's rules, in code this repository owns | Positions come out in integer font units; identity across platforms is observed by the byte-compare, not argued from the code |
| Determinism across versions | A change is a reviewed diff here | A version bump can re-shape every string at once. Exact pin; every re-shape shows under `generated/` and voids approvals (decision 5) |
| Unicode data | Committed files pinned by digest | The shaper's own properties are compiled into it and its dependencies; pinned by version and `Cargo.lock` checksum, not by data file |
| Closed feature list | A feature or lookup type outside the list is refused | The crate applies default features, `liga` among them: the baker must disable what is excluded, and cannot refuse a lookup type it never sees |
| Tool qualification effort | Large: unit tests per feature and lookup type, plus all the evidence of decision 5; largest for Indic | The same locale evidence, plus an assessment of the pinned version for this use and a review of its known gaps at each upgrade. Less code to verify here, more code that is not read here |
| SOUP burden | None for shaping | `harfrust` and every crate it brings (among them `read-fonts`, `bytemuck`, `smallvec`, `bitflags`, `yoke`), each in the SOUP register; `bytemuck` contains `unsafe` |
| Implementation cost and defect risk | Large; a defect is a wrong glyph or a misplaced mark where no fixture looks | Small adapter; the shaping rules are widely exercised by others |
| Same positions as MduX | Not given: a Rust and a C++ implementation are independent | Not given: a HarfBuzz port against MduX's own shaper |

**Neither option makes the two siblings agree by itself, and they do not agree today.** TrustSC
bakes Roboto and MduX bakes DejaVu; TrustSC rounds each advance to pixels before accumulating,
while MduX accumulates the pen in font units and converts once per glyph. The same string therefore
already drifts apart. Agreement for a font and string needs all of: the same font bytes, the same
pixel size, the same feature list, the same conversion rule, and a fixture corpus both projects run
(glyph identifiers and font-unit positions). Rasterised coverage may still differ, because the
rasterisers differ.

**Recommendation: option B**, `harfrust` in `tools/trustsc-font-baker` only. Under either option
what shows that a locale is shaped correctly is the reviewed corpus, the rendered verification and
the native reader of decision 5; owning the code does not replace any of them, and writing an Indic
shaper here is the larger risk of showing a wrong word. MduX reaches the opposite choice for four
reasons. Two apply here too and count against B: positions that follow from rules the project owns,
and a baker that needs only a narrow closed list, not a general engine. Its first, that a library
saves implementation and not qualification, is why the saving is worth taking only if the pinned
version can be assessed. Its fourth, a policy of no third-party code on such paths, is weaker here:
ADR-005 already admits reviewed host tools. The recommendation is weakest on the closed feature list
and on Unicode data, as the table shows. Option A is the better choice if the maintainer ranks a
single implementation owned here above cost and breadth, or wants agreement with MduX to come from
one shared written algorithm.

**The choice is the maintainer's.** No dependency is added by this record. Accepting B means a later
change that adds the crate with its SOUP entries and a check that no crate under `crates/` or
`adapters/` reaches it; accepting A means that change brings the code instead.

### 3. Script tiers and their features

The tiers and lists follow MduX, so a locale means the same thing in both projects. Each list is
closed; a feature counts only once it lands with tests and a fixture corpus.

| Tier | Scripts (representative locales) | OpenType features and Unicode algorithms |
|---|---|---|
| 1 | Extended Latin, Greek, Cyrillic (`en`, `fr`, `vi`, `ru`, `tr`, `uk`) | `cmap`, `ccmp`, `locl`, `kern` (`GPOS` pair adjustment and the legacy table), `mark`, `mkmk`; `GDEF` classes and mark filtering; NFC |
| 2 | Right-to-left (`ar`, `he`, `fa`, `ur`) | UAX #9 at bake time with values, units and identifiers isolated as left-to-right runs; mirroring and `rtlm`; Arabic joining with `isol`, `init`, `medi`, `fina`; `rlig`, `calt`; `mark`, `mkmk`; `curs`; a recorded digit-shape decision |
| 3 | East Asian (`zh-Hans`, `zh-Hant`, `ja`, `ko`) | `cmap` over large sets, per-locale Han forms (`locl` or the font chosen per locale), full-width forms; UAX #14 line breaking; CFF and CFF2 outlines without variations; subsetting |
| 4 | Indic and South-East Asian (`hi`, `bn`, `ta`, `th`) | Syllable clustering and reordering; `nukt`, `akhn`, `rphf`, `blwf`, `half`, `pstf`, `vatu`, `cjct`, `pres`, `abvs`, `blws`, `psts`, `haln`, `abvm`, `blwm`, `dist`, `mark`, `mkmk`; committed break opportunities for Thai |

Excluded from every tier: **vertical text** (`vert`, `vrt2`), **variable fonts** (no instance other
than the default) and **discretionary, historical and optional standard ligatures** (`dlig`, `hlig`,
`liga` where the script does not require them). Required presentation forms (`rlig` and the Indic
features) are applied.

One difference from MduX: TrustSC **refuses** text that is not in NFC and does not normalise it, so
that the reviewed string and the baked string are the same bytes.

### 4. Determinism

Binding on whichever option decision 2 takes:

1. **Integer arithmetic for positions.** The pen accumulates in font units and is converted to
   pixels per glyph with one stated rounding rule, `(pen * pixelSize + unitsPerEm / 2) / unitsPerEm`
   in 64-bit integers, rounding toward negative infinity. This is MduX's rule for a non-negative
   pen. It replaces today's floating-point per-advance rounding and re-bakes every package. Glyph
   rasterisation is outside this rule.
2. **Unicode data the baker reads is committed and pinned by digest**, at one Unicode version:
   normalisation, general category, bidirectional classes, brackets and mirroring, joining types,
   Indic categories, line breaking. No platform classification is consulted. Where option B leaves
   tables inside a dependency, `report.json` records the crate versions and the Unicode version each
   implements. Today `unicode-normalization` carries its own tables and the recipe's
   `unicode_version` does not govern them; that gap closes with this item.
3. **Every resolved option is in the package's `report.json`**: script, language system, direction,
   paragraph level, enabled and disabled features, pixel size, rounding rule, charset, font chain
   with digests, Unicode data digests and shaper identity and version.
4. Unicode algorithms are tested against Unicode's published conformance data. No output depends on
   hash iteration order.

### 5. What "approved for a locale" requires

ADR-004's amendment calls a locale approved when its bytes are baked, digest-bound and verified.
That is necessary and not sufficient. A locale is **approved for a locale claim** only when every
row holds with recorded evidence:

| # | Evidence |
|---|---|
| L1 | Tier, script, direction and the shaping features used, every one implemented |
| L2 | The font fallback chain: each font named by digest, in priority order, with the font that supplies each glyph recorded; a single-font chain is stated as such |
| L3 | Font and text packages covering every string of every screen in the locale, byte-verified |
| L4 | A committed fixture corpus (input strings, expected glyph identifiers and positions, rendering), with the provenance of the expected values |
| L5 | A native reader's review of that corpus: who, when, corpus digest |
| L6 | Every screen verified in the locale by `--verify-ui` |
| L7 | An approval record naming the reviewer of the clinical wording, the date and the package digests approved |
| L8 | The controls of every hazard of decision 6 that applies to the tier, implemented and verified |

**An approval is of digests.** If a re-bake changes the digest of any package named in L7, the
approval is void and L4 to L7 are redone for it; nothing is carried forward.

No locale meets this today. `en-US`, `fr-FR`, `vi-VN` and `ru-RU` have L3 and the existing part of
L6, and lack a fixture corpus, a native reader's review and an approval record. `vi-VN` and `ru-RU`
strings are unreviewed engineering placeholders. They stay declared on ADR-004's terms, and no
stronger claim is made for any of the four.

### 6. Hazards

Recorded in the
[risk management file](../../software_development_file/regulatory/ISO_14971/Risk_Management_File.md),
under `ISO 14971:2019 §5.4 Identification of hazards and hazardous situations`, with MduX's
identifiers where the hazard is the same: a number or unit reordered in bidirectional text
(HAZ-SCRIPT-004), a wrong glyph form (HAZ-SCRIPT-001), a missing or misplaced mark that changes a
word (HAZ-SCRIPT-002) and a fallback font substituting silently (HAZ-SCRIPT-007). Their use-error
side belongs to
`IEC 62366-1:2015 §5.2 Identify frequently used functions and hazard-related use scenarios` and
`IEC 62366-1:2015 §5.5 User interface design and implementation`; L5 is not a substitute for
`IEC 62366-1:2015 §5.7 Summative evaluation` with intended users.

### 7. What stays refused until implemented

This list is closed and only shrinks. An item leaves it in the change that implements it with its
tests and fixtures.

| # | Refused | Enforced today |
|---|---|---|
| X1 | Right-to-left text (Tier 2) | Partly: only a declared `rtl` direction |
| X2 | Combining marks | Yes: `CombiningMark` |
| X3 | Scripts that need contextual forms, reordering or stacking (Arabic, Indic, South-East Asian) | Partly: only through a declared charset or a font that lacks the glyphs |
| X4 | East Asian text (Tier 3) | Partly: the same way |
| X5 | CFF and CFF2 outlines; fonts with variation tables | No |
| X6 | `GSUB` substitution and `GPOS` positioning | Not applied; not refused |
| X7 | Font fallback: a package is baked from one font | Yes: a recipe names one font manifest |

Where the table does not say "Yes", the refusal is a requirement not yet met. The first follow-up
closes X1, X3, X4 and X5 with a check by code point and font table that does not depend on a recipe
declaring a charset. It precedes any shaping work.

Not on the list because they never leave it under this record: non-NFC input, runtime-provided text,
on-device shaping, and the exclusions of decision 3.

### 8. Follow-up: a locale coverage matrix

A machine-readable `docs/i18n/locales.json` with the fields of decision 5, and a
`trustsc-docs-lint` check that refuses a locale marked approved with a missing field or a digest that
differs from the committed package. Named here, not built here.

### 9. Agreement with MduX ADR-028

Agreed: host-only shaping and an unchanged device boundary; the four tiers, their features and the
exclusions of vertical text, variable fonts and optional ligatures; integer positions and committed
Unicode data; resolved options in `report.json`; approval evidence tied to digests; the hazard
identifiers.

Different:

- **Who writes the shaper.** MduX proposes its own and no library. TrustSC leaves the choice open
  and recommends a reviewed host-only crate.
- **Normalisation.** MduX normalises at the input boundary; TrustSC refuses non-NFC text.
- **Voiding.** MduX invalidates evidence for the strings a re-bake changed; TrustSC voids the
  approval of any package whose digest changed.
- **Wording review and corpus review** are separate rows here (L5, L7), possibly separate people.
- **Positions are not the same today** (decision 2); agreement is a goal that needs a shared font
  and corpus, not a property either record gives.

## Consequences

- The runtime stays as it is for every tier, subject to the record changes of decision 1.
- Adopting decision 4 re-bakes every font, text and screen package and the verification files.
- Today's refusals are weaker than "only Latin, Greek and Cyrillic bake" suggests; decision 7 states
  where.
- No locale can be claimed approved until the evidence of decision 5 exists.
