# ADR-010: MedUI i18n and text-budget policy

- **Status:** Accepted
- **Date:** 2026-05-31
- **Related issues:** #6, #8, #9

## Context

The DSL memo requires hardcoded product strings to be forbidden and text rendering to remain deterministic and certifiable.

## Decision

- DSL text properties use `t("key")` references only.
- `build.rs` resolves DSL text keys against the existing approved text package at compile time.
- The compiler measures every approved locale/run for a given text key and rejects any screen whose allocated bounds are smaller than the widest approved translation.
- The runtime path uses the DSL-derived text key to select the compiled text run instead of a hardcoded run identifier in the demo.

## Consequences

- The `hello_world` demo proves that the DSL controls text selection and placement.
- Text overflow is now rejected during `.medui` compilation instead of being deferred to runtime behavior.
- The existing text package stays the single source of truth for approved strings and compiled glyph runs.

## Amendment 2026-12-04: locale tag grammar (#90)

A locale tag is `[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*`, of length 1 to 35: a closed subset of
RFC 5646, checked for shape and not against a registry. `trustsc_text_static::is_locale_tag`
(re-exported by `trustsc-text-schema` and `trustsc`) is the only definition. The font baker, text
package validation (heap and static) and `--locales=` of `--verify-ui` / `--manual-capture` refuse
anything else; the `all` keyword is recognized before the grammar applies.

The grammar admits either letter case, but approvals are compared byte-exactly: `en-US` and `en-us`
are both well-formed and are different approvals. No tag is trimmed or case-folded.

## Amendment 2026-12-04: the budget proof is bound to package digests (#89)

A text budget is proven against particular packages. The compiled screen now records them as
`PackageApproval { locale, package_id, sha256 }`, in three `&'static` lists, which are part of the
canonical screen package and therefore of its digest:

| List | Holds | `locale` |
|---|---|---|
| `approved_text_packages` | the standard package, when any node draws text | one entry per approved locale |
| `approved_font_packages` | each display package a `NumericDisplay` resolved in | `""` |
| `approved_image_packages` | each image package an `Image` node resolved to | `""` |

- `sha256` is the package's `DeterminismEvidence.package_sha256`. The compiler records it only when the
  content it checked hashes to it, and refuses the package otherwise.
- A text or display package has no id field, so its `package_id` is `<family>-<pixel height>px`
  of its first font asset, both of which the digest covers. An image package uses its `id`.
- `CompiledScreenPackage::validate_approvals` refuses a malformed locale, an empty text locale, an
  empty package id, an all-zero digest, a repeated text locale, a repeated (locale, package id) in
  the other two lists, and a screen that draws text with no text approval.
- Every bind (`ScreenTextLayout::from_screen`, `BoundedScreenTextLayout`,
  `ScreenBindings::from_screen`, `FrameworkBuilder::with_screen`) validates the approvals,
  **recomputes the content digest**, requires it to equal the evidence digest, and compares locale,
  id and digest exactly. Any difference is `PackageNotApproved`. Nothing allocates unless it fails.
- A target with no allocator calls `ValidatedTextPackage::require_approval` with the screen's text
  approvals. `trustsc-text-static` cannot see the screen, so that call is the application's
  responsibility: rendering from a static package does not by itself prove it was made.
- The canonical text form is line and `|` delimited. A package with a delimiter inside a field that
  could be mistaken for a boundary has no digest, so it can be neither compiled nor bound.

Re-baking a package changes its digest, so every screen compiled against it must be re-baked; the
screen verify step and `MeduiScreen::compile` fail until it is.
