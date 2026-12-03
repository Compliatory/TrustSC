# ADR-003: Deterministic runtime text package and memory model

## Status

Accepted

## Context

The runtime renderer must guarantee stable glyph submission and avoid heap growth while rendering text in the Vulkan or Vulkan SC UI path.

## Decision

Use an immutable compiled text package containing:

- approved string identifiers
- precomputed glyph runs
- atlas textures and glyph metadata
- numeric token glyph sets and templates
- reproducibility evidence

The runtime shall:

- use fixed-capacity command buffers
- use fixed-point or precomputed glyph positions from the package
- substitute only bounded numeric tokens into approved templates
- reject over-capacity or unknown-token requests explicitly

The runtime shall not perform heap allocation in the draw path and shall not construct new font or shaping objects at runtime.

### Allocation contract by phase

The prohibition above, and ADR-013's per-frame rule, cover the draw path. Startup work is a
separate phase, where two forms of the screen↔text join exist:

| Form | Heap use on success | Intended for |
|---|---|---|
| `ScreenTextLayout::from_screen` | allocates; validates the package | hosts and devices with a heap |
| `BoundedScreenTextLayout::from_validated_package` | none: fixed `MAX_NODES` × `MAX_COMMANDS` storage | targets that forbid allocation during this step |

Both resolve each node through one shared function. The bounded form requires a package validated
beforehand, because validation allocates; exceeding a capacity is an error, never a truncation.
Error values still allocate their message, a repository-wide pattern left unchanged.

This does **not** make TrustSC usable on a target with no allocator at all: `TextPackage` is
heap-backed, package validation allocates, and the crates are not `no_std`. Those would each need
their own decision. `tools/trustsc-alloc-check` verifies the zero-allocation claim; it lives in the
tools zone because a counting global allocator requires `unsafe`, which governed crates forbid.

## Consequences

- Class C rendering stays compatible with offline-compiled Vulkan SC-style constraints.
- Numeric substitution remains possible without turning the runtime into a general-purpose text engine.
- Package schema changes must be controlled because they directly affect the validated runtime contract.
