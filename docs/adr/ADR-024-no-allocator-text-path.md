# ADR-024: A text path for targets with no allocator

## Status

Accepted. Implements Compliatory/TrustSC#59.

## Context

[ADR-003](ADR-003-deterministic-runtime-text-package.md) made the screen↔text join available
without heap allocation, but a target with no allocator at all still could not use TrustSC text:
`TextPackage` is built from `Vec` and `String`, validating it allocates ordering sets, its crates
are not `no_std`, and its error values own a message.

Making the existing crates `no_std` would not be enough. A crate that links `alloc` at all needs a
global allocator, and `ValidationError` is used by every governed crate.

## Decision

Such targets are, in this decision, in scope for **text** only, served by a new governed crate,
`crates/trustsc-text-static`:

- `#![no_std]`, no `alloc`, no dependency but `arrayvec` without default features;
- `StaticTextPackage<'a>`, a borrowed form of the text package that generated code declares as a
  `static`, atlas pixels included;
- `validate()`, restating every rule of `TextPackage::validate` without allocating, and returning
  the `ValidatedTextPackage` that is the only way to render;
- rendering into `ArrayVec` storage: runs, numeric templates, clock, date and input echo;
- `TextError`, a `Copy` enum with no owned data.

The layout rules live in this crate and the heap-backed `trustsc-text-runtime` calls them, and the
plain glyph records are defined here and re-exported by `trustsc-text-schema`. Only validation is
written twice.

`trustsc_build::emit_static_text_package` turns an approved `TextPackage` into that source in a
build script, on the host.

## Evidence

- CI builds the crate for `thumbv7em-none-eabi`, a target with no `std`.
- `tools/trustsc-alloc-check` verifies that validating and rendering allocate nothing, that both
  paths produce the same commands for the approved packages, and that both validators refuse the
  same broken ones. The last is a sample, not a proof that the two rule sets are equivalent.

## Not covered

- The compiled screen: `trustsc-ui` and `trustsc` are not `no_std`, so a no-allocator application
  places text itself, with `layout::place_in` for the anchoring rule.
- Rasterization, presentation and the rest of the SDK. Model inference was added later, outside
  this crate: see the 2026-12-04 amendment of
  [ADR-017](ADR-017-zero-soup-ml-inference-pipeline.md) (#94).
- Validation cost is quadratic in collection sizes; it is meant to run once at startup and has not
  been timed on target hardware.
- No target has been run on. This is not a certification or conformance claim.

## Consequences

- A change to a package rule must be made in both validators.
- A change to a layout rule is made once and reaches both paths.
- `TextError` messages are what the heap path now reports for the layout failures it shares.

## Amendment 2026-12-04: `sha2` and package approvals (#89)

`trustsc-text-static` now also depends on `sha2` without default features (`no_std`, no
allocation), to recompute a package's content digest at bind time
([ADR-010](ADR-010-medui-i18n-and-text-budget-policy.md), amendment on package approvals). It
holds the one definition of the canonical text form, which `trustsc-text-authoring` and the heap
`TextPackage` use too. `ValidatedTextPackage::require_approval` is the bind-time check; its cost is
linear in the package size and has not been timed on target hardware.
