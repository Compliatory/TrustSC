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
