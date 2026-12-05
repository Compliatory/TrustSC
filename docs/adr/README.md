# Architecture decision records

Every ADR below is `Status: Accepted` unless its row says otherwise. They are the authoritative source for *why* an
architectural boundary exists — read them before proposing a change that would cross a governed/
adapter/tools boundary, or alter a compile-time-only contract.

| ADR | Title | Summary |
|---|---|---|
| [ADR-001](ADR-001-safety-critical-text-rendering-architecture.md) | Safety-critical text rendering architecture | Full Unicode/shaping/bidi handling stays offline; the runtime only consumes pre-compiled, immutable text packages. |
| [ADR-002](ADR-002-reproducible-font-asset-pipeline.md) | Reproducible font asset pipeline | Deterministic, byte-verified glyph-atlas compilation from a vendored, provenance-tracked font asset. |
| [ADR-003](ADR-003-deterministic-runtime-text-package.md) | Deterministic runtime text package and memory model | The runtime text package is immutable and self-validating at startup — no allocation, no reparsing. |
| [ADR-004](ADR-004-unicode-localization-and-fallback-policy.md) | Unicode, localization, and fallback policy | How approved locales, fallback, and text budgets are enforced at build time. |
| [ADR-005](ADR-005-pure-rust-project-boundary-and-dependency-policy.md) | Pure-Rust project boundary and dependency policy | Defines the governed (`crates/`) vs. edge-adapter (`adapters/`) vs. host-only (`tools/`) trust zones that everything else builds on. |
| [ADR-006](ADR-006-vulkan-versus-vulkansc-profile-strategy.md) | Vulkan versus Vulkan SC profile strategy | How Class B (Vulkan) and Class C (Vulkan SC) targets share one UI policy layer. |
| [ADR-007](ADR-007-compliance-evidence-and-generated-artifact-ownership.md) | Compliance evidence and generated artifact ownership | The bake/`report.json`/CI-`verify` pattern used by every generated evidence artifact in the repo. |
| [ADR-008](ADR-008-deterministic-medui-dsl-boundary.md) | Deterministic MedUI DSL boundary | `.medui` is parsed and validated only at build time — never on-device. |
| [ADR-009](ADR-009-medui-compilation-and-generated-artifacts.md) | MedUI compilation and generated artifacts | How a `.medui` file becomes a generated `CompiledScreenPackage` Rust module. |
| [ADR-010](ADR-010-medui-i18n-and-text-budget-policy.md) | MedUI i18n and text-budget policy | Every `t("key")` reference is checked at compile time against all approved locales' widths. |
| [ADR-011](ADR-011-medui-safety-monitor-and-vulkan-viewport-contract.md) | MedUI safety-monitor and VulkanViewport contract | The `@safety_critical` annotation and the bounded realtime viewport data plane. |
| [ADR-012](ADR-012-presentation-adapter-crates-and-shader-artifacts.md) | Presentation adapter crates, the `adapters/` directory, and shader artifact evidence | Formalizes `adapters/` and the committed, byte-verified SPIR-V shader evidence pattern. |
| [ADR-013](ADR-013-host-preview-and-bounded-realtime-contract.md) | Host preview of Vulkan SC profiles and the bounded realtime contract | How a Class C application can be previewed on ordinary Vulkan hardware. |
| [ADR-014](ADR-014-precise-positioning-and-image-asset-governance.md) | Precise positioning, image asset governance, and theme colors | Pixel-exact `position:` layout, governed image assets, and theme color tokens. |
| [ADR-015](ADR-015-widget-organization-principles.md) | Widget organization principles | Compiled-retained structure, immediate-mode data plane, bounded input events. |
| [ADR-016](ADR-016-automated-ui-verification-and-manual-generation.md) | Automated UI verification and manual generation | Offscreen rendering, rendered-truth checks, and evidence reports (`--verify-ui`). |
| [ADR-017](ADR-017-zero-soup-ml-inference-pipeline.md) | Zero-SOUP machine-learning inference pipeline | Weights as baked, byte-verified data; a from-scratch, fail-closed deterministic inference engine. |
| [ADR-018](ADR-018-signal-trace-node.md) | SignalTrace node and 2D line-strip pipeline | A bounded scrolling-waveform primitive for raw physiological signals. |
| [ADR-019](ADR-019-regulatory-standards-reference-corpus.md) | Regulatory standards reference corpus and software development file scaffold | The `docs/<standard>/` LLM-citable corpus (IEC 62304, ISO 13485, ISO 14971, IEC 62366-1, IEC 81001-5-1; amended 2026-12-04 to add IEC 60601-1-8, clause mapping unverified) and the `software_development_file/templates`/`regulatory` tree. |
| [ADR-020](ADR-020-ai-interaction-standardization.md) | AI interaction standardization | Committed `AGENTS.md` as the canonical agent instruction file, Agent Skills under `.agents/skills/`, the `trustsc-docs-lint` citation linter in CI, and the no-MCP-servers policy. |
| [ADR-021](ADR-021-repository-migration-to-trustsc.md) | Repository migration to TrustSC | New repository, byte-identical history (no rewrites, no backdating), old repository archived; the `mdux-*` → `trustsc-*` rename follows as separate PRs. |
| [ADR-022](ADR-022-medui-studio-hosted-designer.md) | MedUI Studio — hosted interactive designer | A hosted web service (not native/local/Figma) lets a manager design `.medui` screens without a developer; reuses the compiler and `OffscreenRenderer` in-process, saves via a propose-change PR flow through the unchanged CI gate. |
| [ADR-023](ADR-023-themes-and-token-families.md) | Multiple baked themes and token families | Themes as baked, closed-set packages that vary appearance but never geometry; token vocabulary and refusal rules. Not yet implemented. |
| [ADR-024](ADR-024-no-allocator-text-path.md) | A text path for targets with no allocator | A `no_std`, alloc-free crate holds a static text package, its validation and the layout rules the heap path shares. |
| [ADR-025](ADR-025-component-admission-criteria.md) | Component admission criteria and the component inventory | Proposed, amended 2026-12-05. Twelve criteria for a dictionary component, a four-criterion floor, a linted machine-readable inventory, and the labelling of local extensions. |
| [ADR-026](ADR-026-locally-versioned-observation-profiles.md) | Locally versioned observation profiles for the rendered checks | Proposed, amended 2026-12-05. A `trustsc.local/<name>` id and version per `--verify-ui` predicate, the exact arithmetic of each, and why none maps to a shared rendered rule as it stands. |
| [ADR-027](ADR-027-bounded-input-and-critical-action.md) | Bounded input events, update order and critical-action policy | Proposed, amended 2026-12-05. Platform event vocabulary and queue, integer coordinate mapping, occlusion, press/release, editing bounds, and a traced critical action the host executes; amends ADR-015. |
| [ADR-028](ADR-028-governed-draw-list-and-tessellated-primitives.md) | Governed draw list with tessellated primitives | Accepted 2026-12-05. A `no_std` draw list with caller-owned storage and declared primitive costs, CPU tessellation with deterministic trigonometry, clip and opacity; extends ADR-012/013. The renderer consumes it for solid chrome. |
| [ADR-029](ADR-029-nested-containers-column-grid-overlay.md) | Nested containers, Column, Grid and Overlay | Proposed, amended 2026-12-05. Three local-extension containers nesting to depth four, solved at build time; node order is hit order, paint follows it through layered passes, and a golden-referenced node cannot be covered. |
| [ADR-030](ADR-030-script-support-and-locale-approval.md) | Script support and locale approval | Accepted as direction only, 2026-12-05. Shaping stays on the host; own shaper versus reviewed crate is deferred; script tiers, what stays refused and what approving a locale requires; amends ADR-004. |
| [ADR-031](ADR-031-audit-trail-ownership-and-bounds.md) | Audit trail ownership, export and bounds | Accepted 2026-12-05. The toolkit records and the host persists, through a sink called once per event; the in-memory trail is bounded, drops the newest event and counts it. |
| [ADR-032](ADR-032-alignment-with-medui-and-mdux.md) | Alignment with MedUI and MduX | Accepted 2026-12-05. MedUI is authoritative, MduX is the reference where it is silent, an MduX defect is fixed in MduX; how a new divergence is flagged. |

A [review of ADR-025 to ADR-031](../governance/proposed-adr-review-025-031.md) prepared the
maintainer's decision of 2026-12-05; the status and amendments of each record state its outcome.

See also [`docs/governance/soup-register.toml`](../governance/soup-register.toml) for the
third-party dependency register these ADRs reference, and
[`docs/regulatory-compliance.md`](../regulatory-compliance.md) for how this ADR trail fits into
an IEC 62304 technical file.
