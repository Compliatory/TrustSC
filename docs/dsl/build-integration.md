# MedUI DSL build integration

## Build flow (recommended: `trustsc-build`)

Most applications should use the `trustsc-build` helper crate instead of calling
`trustsc-ui-dsl-authoring` directly:

```rust
// build.rs
fn main() -> Result<(), Box<dyn std::error::Error>> {
    trustsc_build::MeduiScreen::new("hello_world.medui")
        .surface(800, 480)
        .compile()
}
```

```rust
// src/main.rs (or lib.rs)
trustsc::include_medui_screen!();
// exposes medui_screen::screen() -> &'static trustsc::CompiledScreenPackage,
// medui_screen::primary_text_node_id() -> &'static str
// and medui_screen::GENERATED_MEDUI_SCREEN_DIGEST
```

1. author `hello_world.medui`
2. `build.rs` recompiles when the file changes (`MeduiScreen::compile` emits
   `cargo:rerun-if-changed`)
3. `MeduiScreen::compile` resolves the approved text package via
   `trustsc::default_standard_text_package()` and `trustsc::default_display_text_package()` (the
   ADR-013 pair — `NumericDisplay` budgets resolve in the display package) and calls
   `trustsc-ui-dsl-authoring` to parse, validate,
   and compile the file — every `t("key")` reference is checked against all approved locales, and
   the compiler rejects any component whose allocated bounds are smaller than the widest approved
   translation
4. the compiler writes a generated Rust module to `$OUT_DIR/trustsc_medui_screen.rs`, with every type
   qualified against `::trustsc` so the including file needs no `use` statements
5. `trustsc::include_medui_screen!()` includes that module as `medui_screen`, exposing `screen()` and
   `primary_text_node_id()` alongside the lower-level `GENERATED_MEDUI_PACKAGE` /
   `GENERATED_PRIMARY_TEXT_NODE_ID` items

## Compiled-screen package and digest

The compiled screen is committed evidence
([ADR-009](../adr/ADR-009-medui-compilation-and-generated-artifacts.md)):
`generated/screens/<screen-id>/package.json` and `report.json`.

```sh
cargo run --locked -p trustsc-screen-baker -- bake \
    tools/trustsc-screen-baker/fixtures/hello-world.toml \
    generated/screens/HelloWorld/package.json generated/screens/HelloWorld/report.json
```

`verify` takes the same arguments, recompiles and compares the bytes of both files; CI runs it for
every screen. The recipe names the screen id, the `.medui` source (relative to the repository root,
from which the tool is run) and the surface, which must match the application's `build.rs`.
`MeduiScreen::compile` fails when `generated/screens/<screen-id>/package.json`, next to the nearest
`Cargo.lock` at or above `CARGO_MANIFEST_DIR`, differs from what it compiled. A project with no
`generated/` directory there has its build script rerun on every build, so that a package added
later is not missed.

The report records the tool, the source path and SHA-256, the recipe's SHA-256, the SHA-256 of
every approved font and image package document offered to the compiler, and the screen digest. A
change to any of them, a comment in the source included, requires a new bake.

### Encoding (the screen digest of ADR-023 §1)

**The screen digest is the SHA-256 of the bytes of `package.json`**, as 64 lowercase hexadecimal
digits. The bytes are UTF-8 JSON, indented by two spaces per level, `": "` after each key, one
member or element per line, `[]` for an empty array, LF line ends and one final LF. Numbers are
decimal integers. Strings escape `"`, `\`, LF, CR and tab with a backslash, other characters below
U+0020 as `\u00xx`, and nothing else. Object keys appear in exactly this order:

| Object | Keys |
|---|---|
| root | `schemaVersion` (2), `id`, `surface`, `layout`, `nodes`, `goldenReferences`, `approvedTextPackages`, `approvedFontPackages`, `approvedImagePackages` |
| package approval | `locale`, `packageId`, `sha256` (64 lowercase hexadecimal digits) |
| `surface` | `width`, `height` |
| `layout` | `kind` (`Vertical`, `Horizontal`), `spacing`, `padding` |
| `bounds` | `x`, `y`, `width`, `height` |
| node | `id`, `kind`, `bounds`, then the keys of its kind |
| golden reference | `nodeId`, `bounds`, `textKey`, `colorToken`, `cvChecks` |

| Node `kind` | Further keys |
|---|---|
| `CriticalButton` | `requirementId`, `textKey`, `colorToken`, `onPress` (`NoOp`, `TriggerHalt`) |
| `VulkanViewport` | `streamSource` |
| `SignalTrace` | `streamSource`, `colorToken` |
| `Label` | `textKey`, `colorToken` |
| `Clock` | `format` (`TimeSeconds`, `DateTimeSeconds`) |
| `NumericDisplay` | `requirementId`, `templateId`, `source`, `colorToken` |
| `StatusIndicator` | `requirementId`, `source`, `stateTextKeys`, `colorTokens` |
| `Panel` | `colorToken` |
| `Image` | `imageId` |
| `Button` | `textKey`, `colorToken`, `source`, `requirementId` |
| `TextInput` | `source`, `maxLength`, `glyphSetId`, `colorToken`, `requirementId` |

An absent optional value (`textKey`, `colorToken`, `requirementId`) is `null`, never omitted.
`nodes`, `goldenReferences`, `stateTextKeys` and `colorTokens` keep the compiled order; `cvChecks`
(`Bounds`, `ColorHash`) is sorted ascending by name. `approvedTextPackages` is sorted by locale, the
other two approval lists by package id; a locale-free entry has `"locale": ""`. A change to this encoding raises
`schemaVersion`. The emitter is `trustsc_ui_dsl_authoring::emit_screen_package_json`.

### Package approvals

The screen records the packages it was compiled against, and every bind to a package refuses any
other with `PackageNotApproved`
([ADR-010](../adr/ADR-010-medui-i18n-and-text-budget-policy.md), amendment on package approvals).
Re-baking a font or image package therefore requires re-baking the screens that use it. A screen
written by hand rather than compiled needs the same entries, or it does not bind.

## Locales and review status

A screen's text is checked and approved in every locale the standard font package declares:
`en-US`, `fr-FR`, `vi-VN` and `ru-RU`.

**`vi-VN` and `ru-RU` are unreviewed engineering placeholders.** No native reader or domain expert
has reviewed their on-screen strings or their manual prose, and they are not approved for clinical
use. A package approval for them records which bytes are drawn, not that the wording is right.
Replace them with reviewed wording, or remove the locales, before an operator can see them.
The [review sheets](../verification/locale-review/README.md) record a native-reader review; none has
taken place.

Approved text must lie inside the recipe's `[[charset]]`, be in Normalization Form C and hold no
combining mark; see [ADR-004](../adr/ADR-004-unicode-localization-and-fallback-policy.md).

## ML model build step (ADR-017)

`trustsc-build` also exposes a `ModelPackage` builder alongside `MeduiScreen`, for any application
embedding an on-device ML model (ADR-017) — independent of whether its screen has a `SignalTrace`
node: a model can drive a `NumericDisplay`/`StatusIndicator` with no trace in sight, and a screen
can have a `SignalTrace` with no model behind it at all.

```rust
// build.rs
fn main() -> Result<(), Box<dyn std::error::Error>> {
    trustsc_build::MeduiScreen::new("neurosense.medui").surface(1920, 1080).compile()?;
    trustsc_build::ModelPackage::new("../../generated/models/eeg-demo/package.json").compile()
}
```

```rust
// src/lib.rs
trustsc::include_model!();
// exposes medui_model::model() -> trustsc::ModelPackage
```

The same JSON-to-Rust codegen doctrine applies: `ModelPackage::compile` reads the committed,
already-baked-and-verified `generated/models/<id>/package.json` (produced by `tools/trustsc-ml-baker`
from a recipe — never from a raw Hugging Face download at build time) and transcribes it into a
generated `$OUT_DIR/trustsc_ml_model.rs`. Swapping which `package.json` this points at — a Hugging
Face demonstrator vs. a manufacturer's own clinically-qualified weights, both baked by the
identical pipeline — is the "weights are data" story: no application code changes. The
application does state which package it approves, as a `trustsc::ModelApproval` written in its own
source and required by `Classifier1D::new`; the build does not generate it, and any other package is
refused ([ADR-017](../adr/ADR-017-zero-soup-ml-inference-pipeline.md), amendment of #182).

## Checking a `.medui` file without building

`tools/trustsc-medui-check` validates a single file and prints compiler diagnostics, for instant
feedback while hand-editing a screen without building an example app or waiting on a `build.rs`
run:

```sh
cargo run -p trustsc-medui-check -- path/to/screen.medui
```

Prints `OK <screen name> (<N> nodes)` and exits `0` on success; otherwise prints each diagnostic
(with a line number when the parser produced one — semantic errors caught during compilation,
like an unknown color token, don't carry one) to stderr and exits `1`. A screen with no `surface:`
pin is checked against the same 800×480 default `tools/trustsc-medui-studio` and
`examples/hello_world`'s own `build.rs` use.

### Explaining a diagnostic

`--explain <CODE>` (or `--explain=<CODE>`) prints a diagnostic's severity, summary and fix hint,
with a minimal failing screen and its corrected form. Where the fault is outside the source (an
unreadable file, a faulty package), a `Condition:` line says what it is. `--format=json` prints the
same content as an object (`code`, `severity`, `summary`, `fixHint`,
`example { condition, failing, corrected }`). An unknown code lists the known ones.

```sh
cargo run -q -p trustsc-medui-check -- --explain MEDUI-E050
```

The examples are in `crates/trustsc-ui-dsl-authoring/src/examples.rs`; a test compiles every pair.

### Dumping what the compiler resolved

`--dump-ir <file.medui>` compiles the screen against the same approved packages and surface as a
check and prints its intermediate representation. It is the
[committed screen package](#compiled-screen-package-and-digest), in the same encoding, with two
additions, so it is not the file the screen digest is taken over:

- `surface.declaredInSource`: `false` when the 800x480 default was used;
- `textBudgets`, last: one entry per text key of a node (`nodeId`, `textKey`, `boxWidth`,
  `locales[] { locale, width, lines }` sorted by locale, `widestLocale`). A `Clock`,
  `NumericDisplay` or `TextInput` has one entry with a `null` `textKey` and the locale `""`: its
  worst-case content.

```sh
cargo run -q -p trustsc-medui-check -- --dump-ir examples/class_c_monitor/neurosense.medui
```

A screen that does not compile prints its diagnostics and no IR.

Exit codes of every mode: `0` ok, `1` findings, `2` usage (`--help` lists them).

## Manual / advanced flow

`trustsc_ui_dsl_authoring::compile_medui_file_to_rust_module` remains available directly for callers
that need a non-default output path, a custom `crate_path` (e.g. crate-internal tests that
re-export the same types locally instead of depending on `trustsc`), or to compile from an
already-loaded `TextPackage` rather than the standard one. `trustsc-build`'s `MeduiScreen` is a thin,
opinionated wrapper around this function plus `CompileOptions::new` — nothing it does is
unavailable to a caller who wires the lower-level API up by hand.

## Current generated outputs

- static screen metadata
- resolved bounds
- compile-time text-budget validation against the approved text package
- golden-reference entries for `@safety_critical` nodes
- package approvals, as `&'static` data

## Current demo proof

The `hello_world` Vulkan path now uses the generated screen package to:

- resolve the text key
- select the compiled text run
- position the text from DSL-derived bounds
