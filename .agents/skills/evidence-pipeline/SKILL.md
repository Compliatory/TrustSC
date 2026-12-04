---
name: evidence-pipeline
description: Regenerate or verify the deterministic evidence artifacts under generated/ and adapters/trustsc-vulkan-winit/shaders/generated/ (fonts, images, shaders, ML model packages, compiled screens). Use when a change touches any baked artifact, a baker fixture/recipe, a shader source, a vendored asset, or when CI's verify steps fail.
---

# Evidence pipeline

Every generated artifact in this repo follows the ADR-007 pattern: a host-only baker in `tools/`
consumes a committed recipe (`tools/<baker>/fixtures/*.toml`), deterministically produces the
artifact plus a `report.json`, and CI re-verifies the committed bytes on every push.

**Never hand-edit anything under `generated/` or `adapters/trustsc-vulkan-winit/shaders/generated/`**
— always regenerate through the baker, then commit the changed bytes together with the recipe
change that caused them.

## The five bakers

| Baker | Recipe fixtures | Output |
|---|---|---|
| `trustsc-font-baker` | `tools/trustsc-font-baker/fixtures/*.toml` | `generated/fonts/<id>/{package.json,report.json}` |
| `trustsc-image-baker` | `tools/trustsc-image-baker/fixtures/*.toml` | `generated/images/<id>/{package.json,report.json}` |
| `trustsc-shader-baker` | `tools/trustsc-shader-baker/fixtures/text-shaders.toml` | `adapters/trustsc-vulkan-winit/shaders/generated/*.spv` + `report.json` |
| `trustsc-ml-baker` | `tools/trustsc-ml-baker/fixtures/*.toml` | `generated/models/<id>/{package.json,report.json}` |
| `trustsc-screen-baker` | `tools/trustsc-screen-baker/fixtures/*.toml` | `generated/screens/<screen-id>/{package.json,report.json}` |

Two subcommands each:
- `bake <recipe> <out...>` — regenerate the artifact (run after changing a recipe, GLSL source,
  vendored font/image, or model definition).
- `verify <recipe> <artifact> <report>` — byte-verify the committed artifact (what CI runs; see
  the exact argument lists in `.github/workflows/ci.yml` or the CI-replay block in `AGENTS.md`).

`trustsc-ml-baker` also has `import` (pulls Hugging Face `safetensors` into a recipe): it is an
offline, host-only authoring aid — it never runs in CI and its output recipe must be
human-reviewed before committing.

## Recipe keys and tool commands

Before writing or editing a recipe, read its JSON Schema under `docs/recipes/` (it describes the
parsed TOML; unknown keys are refused). `docs/tools/manifest.json` lists every tool, its commands
and what it bakes. After changing a tool's `--help` or a CI verify line, regenerate it with
`cargo run -p trustsc-docs-lint -- tool-manifest`; after changing a recipe type, update its schema
(the tool's tests compare them).

## Source assets vs. evidence

- `assets/` (e.g. `assets/fonts/roboto/`) holds approved **source** assets with provenance
  manifests (`font-manifest.toml`) — changing one requires updating its manifest.
- `generated/` holds **derived** evidence — reproducible from sources + recipes, but committed so
  CI can prove nothing drifted.
- `generated/manual/` is the user manual (ADR-016 §7), produced by `--manual-capture` plus
  `trustsc-manual-gen` rather than a baker; the committed bytes are the lavapipe rendering — see
  `docs/verification/ui-verification.md`.
- `generated/verification/` is the exception: `--verify-ui` output, regenerated fresh each run,
  gitignored, uploaded as a CI artifact only.
- `generated/screens/<id>/verification.json` is committed and pixel-free: `--verify-ui` compares
  it, `--bake-verification` writes it (never in CI).

## After any bake

```bash
cargo test --locked --quiet                     # runtimes self-validate packages at load
cargo run --locked -q -p <baker> -- verify ...  # confirm the committed bytes verify
```

Then run the relevant example with `--headless-smoke` if the artifact feeds one. Bakers and their
dependencies are SOUP-registered host tooling (`docs/governance/soup-register.toml`) and must
never be linked into `crates/` or shipped in runtime artifacts.
