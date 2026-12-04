# ADR-009: MedUI compilation and generated artifacts

- **Status:** Accepted
- **Date:** 2026-05-31
- **Related issues:** #6, #7, #8

## Shared decision identity

This record is TrustSC's Rust realization of
[`MEDUI-DEC-003`](https://github.com/Compliatory/MedUI/blob/c8cc45ecec2f2dfd84940b9efc17c613e691cc0d/decisions/MEDUI-DEC-003-compiled-screen-semantics.md).
The shared record defines compiled meaning; this ADR remains authoritative for generated Rust and
TrustSC's build integration.

## Context

The DSL must produce evidence that can be audited, diffed, and consumed by runtime code without parsing the original `.medui` source.

## Decision

- `examples/hello_world/build.rs` compiles `.medui` source into a Rust module stored in `OUT_DIR`.
- The host-side compiler lives in `crates/trustsc-ui-dsl-authoring` and is used as a build dependency only.
- Generated artifacts contain:
  - static screen layout data
  - node metadata required by the runtime
  - golden-reference entries for `@safety_critical` nodes
- Generated Rust modules are treated as build output and evidence, not as hand-edited source.

## Consequences

- A broken or missing `.medui` file fails the build instead of degrading silently.
- Runtime crates remain free of DSL parsing logic.
- Future work may add generated C headers/tables for external safety monitors without changing the core source-of-truth model.

## Amendment (2026-12-04): the compiled screen is committed evidence

The generated Rust module stays build output. The compiled screen it renders is now also committed
as `generated/screens/<screen-id>/{package.json,report.json}`, baked and verified by
`tools/trustsc-screen-baker`, and a build whose compiled screen differs from the committed package
fails. The encoding and digest are defined in
[build integration](../dsl/build-integration.md#compiled-screen-package-and-digest).
