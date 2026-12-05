# Automated UI verification (ADR-016)

TrustSC validates layout at compile time (containment, overlap, per-locale text budgets —
[MedUI DSL reference](../dsl/overview.md)), but a compiled layout is a claim about what *should*
render. `--verify-ui` is the run mode that checks what actually did: it renders a screen offscreen
through the exact same command-recording path a real window uses, runs a pure pixel-level check
engine against the captured frame, and writes a deterministic JSON report plus PPM screenshots as
evidence. This page is the operator guide: how to run it, what each check means and how strict it
is, the report schema, and how to bootstrap and refresh the one check that needs a committed
baseline.

Golden references (`@safety_critical(cv_check: [...])` and every positioned node's automatic
`Bounds` reference — see [the safety-monitor contract](../dsl/safety-monitor-contract.md)) are
compiled build output before this page's machinery ever runs. `--verify-ui` is their first actual
*consumer*: the piece that turns a static reference sitting in a compiled package into a pass/fail
result against real rendered pixels.

## Running it

`--locales=` takes the keyword `all` or comma-separated locale tags, taken as written: a space, an
empty entry or a tag outside the grammar of ADR-010 (amendment of 2026-12-04) is refused. So are a
tag named twice and, on a screen that draws text, a locale the screen is not approved for.

```sh
# a single locale (defaults to the app's configured locale if --locales is omitted)
cargo run -p hello_world -- --verify-ui=generated/verification --locales=en-US

# every locale the standard text package declares
cargo run -p class_c_monitor -- --verify-ui=generated/verification --locales=all

# an explicit list
cargo run -p class_c_monitor -- --verify-ui=generated/verification --locales=en-US,fr-FR

# only one registered scenario (App::with_scenarios), instead of every one
cargo run -p class_c_monitor -- --verify-ui=generated/verification --scenario=ack-flow
```

`--verify-ui` also compares each screen with its committed
[`verification.json`](#committed-verification-file-verificationjson), and each replayed scenario
with its [`scenario-verification.json`](#scenario-evidence); `--bake-verification` writes them
instead.

`--verify-ui` and `--headless-smoke` are mutually exclusive run modes on the same `App`.
A run that fails does so only *after* writing every report — a CI failure still leaves the full
evidence set to download and inspect.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | every check and scenario step passed and the [reconciliation](#obligations-and-reconciliation) found nothing |
| 1 | a check, a scenario step or script rule, the reconciliation or a comparison with a committed verification file failed |
| 2 | usage error: a malformed, repeated or unapproved locale, an unknown `--scenario`, a malformed argument, two run modes, `--bake-verification` without every approved locale |
| 3 | the run could not be carried out: no Vulkan device, an unreadable or refused package, a node with no single ground, a file that cannot be written |

`App::run_from_env` ends the process with these codes; a caller of `App::run` gets a
`trustsc_vulkan_winit::VerifyUiError` (`exit_code()`). They cover the run mode only: an application
that fails before calling it (building its framework, say) exits as its own `main` decides.

Requires a Vulkan ICD (CI uses lavapipe, Mesa's software rasterizer — `sudo apt install
mesa-vulkan-drivers`; a real GPU driver also works locally, see below).

### Output layout

```text
generated/verification/<software-item>/<locale>/
    report.json          # schema v1, see below
    screenshot.ppm        # the base (non-scenario) capture, binary PPM (P6) — RGB only, no alpha
    step-<scenario-id>-<label>.ppm   # one per scenario capture step, when scenarios ran
generated/verification/<software-item>/baselines/lavapipe/<locale>.txt
    # committed lavapipe ColorHash baselines — see "Tier 2" below; empty/absent until bootstrapped
```

`<software-item>` is the device's configured software item (`DeviceContext`) — not the screen id
(two applications can compile the same screen id) and not the crate/version-derived framework
identity, which is shared by every application. `generated/verification/` is **not** committed
evidence like the baked font/image/model packages elsewhere under `generated/`: it is
`.gitignore`d, regenerated fresh on every run, and uploaded as a CI artifact
(`ui-verification-evidence`) rather than checked in. The one thing deliberately promoted out of
that tree into a real committed gate is the lavapipe `ColorHash` baseline file, and that promotion
is a manual `git add -f`, never automatic — see [Tier 2](#tier-2-color_hash-exact-lavapipe-only).

## Check vocabulary

The exact arithmetic of each check, its versioned observation-profile identity and its relation to
the shared MedUI rendered rules are recorded in
[ADR-026](../adr/ADR-026-locally-versioned-observation-profiles.md) (proposed). A matching name is
not a matching measurement. Each report check records its profile as `observation_profile`.

Every check in `crates/trustsc-ui-verify` is pure (no GPU, no window, unit-testable on synthetic
pixel buffers) and falls into one of two tiers.

### Tier 1: property checks (every backend, every run)

These are the certified gate — they run everywhere, on any Vulkan implementation, and encode a
*property* of correct rendering rather than an exact pixel match, so they aren't sensitive to
driver-level antialiasing/rounding differences between backends.

| Check | What it measures | Applies to | Tolerance |
|---|---|---|---|
| `golden_bounds` | Every ink pixel found in a golden-reference node's search region (declared bounds + 8px margin) stays inside the declared bounds (profile version 2). Outside those bounds, pixels inside another node that is not a `Panel` are that node's own and are skipped: a spill or displacement into an abutting node is not seen. Background is resolved per-pixel against the node's own chrome or an enclosing Panel's fill, so a label sitting on a themed panel isn't misjudged. No ink found at all is vacuously contained (a node can legitimately be full-bleed its own background color). | Every golden-reference entry (`@safety_critical` and every positioned node — ADR-014) | "ink" = any RGBA channel differing from the resolved background by more than 8 UNORM steps |
| `chrome_color` | A node's own solid, glyph-free fill matches its resolved theme color. A `Panel` is not sampled under content or under a later `Panel` (profile version 2). Sampled from edge-inset bands that stay clear of any centered label/caret (`Panel`, `Button`/`CriticalButton` face, `TextInput` field — the latter checked against `Theme.Colors.Neutral` scaled by 0.35, the adapter's actual unfocused-field tint, not the node's own `color_token`, which tints the caret). Not run for kinds with no solid glyph-free region to sample (`Label`, `Clock`, `NumericDisplay`, `Image`, `VulkanViewport`, `SignalTrace`) or whose active color depends on runtime state this pure engine doesn't carry (`StatusIndicator`). | `Panel`, `Button`, `CriticalButton`, `TextInput` | ≤1 UNORM step per channel; zero samples is always a fail, never a vacuous pass |
| `text_presence` | The number of ink pixels in the node's bounds is the number the baked run paints (profile version 3): at least the pixels the run covers by 64/255 or more, at most the pixels it covers at all. The box size does not matter. Catches blank, clipped, largely incomplete or wrong-density text; it does **not** compare positions or shapes, so other ink of the same amount passes (limits in ADR-026). Only checked for statically-known text (`Label`/`Button`/`CriticalButton`) — dynamic content (`Clock`, `NumericDisplay`, `StatusIndicator`, `TextInput`) has no compile-time run to count. | Static text-bearing nodes | see `TextPackage::run_ink` and `text_presence_check` |
| `ink_containment` | Zero ink pixels found outside a node's own bounds within an 8px margin (profile version 2). A pixel on a `Panel` is compared with the panel's fill, so content spilling onto an enclosing or neighbouring panel fails. Pixels inside the bounds of another node that is not a `Panel` are that node's own and are skipped: a spill into an abutting node is not seen. | Every compiled node but `Panel` | 8px search margin; ink = more than 8 UNORM steps from the panel fill or clear colour |
| `text_contrast` | The best tenth of a text node's drawn pixels, and at least eight, reaches 4.5:1 (WCAG 2 ratio, provisional) against its local background. An empty text input is skipped. | Every node that draws text | ratio ≥ 4.5 |

### Ground-based checks (every backend, every run)

These three call a pixel *painted* when it differs in any channel from the **ground**, which the
driver takes from the compiled screen (the colour of the `Panel` under the node, else the clear
colour) and never from the frame. Their exact arithmetic is
[ADR-026 §7](../adr/ADR-026-locally-versioned-observation-profiles.md).

| Check | What it measures | Applies to | Findings |
|---|---|---|---|
| `extent_equality` | The painted extent inside the golden rectangle equals that rectangle. | `Bounds` golden references of `Button`, `CriticalButton`, `Image` | `region_outside_frame`, `nothing_painted`, `bounds_differ` |
| `tint_composition` | Every painted pixel of the golden rectangle could be a blend of the ground and the colour token (one UNORM step allowed), and one pixel is exactly the tint. | `ColorHash` golden references of `Label` | `no_tint_to_compare`, `region_outside_frame`, `nothing_painted`, `foreign_colour`, `tint_absent` |
| `region_painted` | At least one pixel of the node differs from the ground. | `SignalTrace`, `VulkanViewport`, `NumericDisplay`, `Clock`, `TextInput`, `StatusIndicator`, in scenario step captures only | `region_outside_frame`, `nothing_painted` |

Their limits:

- `extent_equality` does not look outside the rectangle: content that fills it and also spills out
  passes. It judges extent only, not what fills it, so a wrong image of the right size passes.
- An image asset whose margin is transparent or equal to the ground fails it; crop the asset.
- It is not run on `Label`, whose rectangle is a text budget larger than the ink of any one locale.
- `tint_composition` is not run on buttons, which paint two colours, nor on dynamic content. It
  does not know which glyphs were drawn: any shape in the right tint that reaches full coverage
  passes.
- `region_painted` is the weakest claim: not what was drawn. A `TextInput` passes on its own field
  face with no text, and an unfed trace or viewport passes on its flat drawing. A screen without scenarios gets no `region_painted` check, so `hello_world`'s
  viewport is not covered by it.
- The ground is a single colour: the run stops if a node that needs one lies partly on a panel.

### Tier 2: `color_hash` (exact, lavapipe-only)

`ColorHash` is a SHA-256 of the golden rect's raw RGBA bytes at the authored extent — an *exact*
byte comparison, not a tolerance-based property check, so it can only ever be meaningful against a
baseline captured on the identical rendering backend. Baselines are **lavapipe-only**: on any other
backend (a real GPU driver, a different lavapipe version) the check reports `no_baseline`, which is
informational, never a pass — `CheckOutcome::is_pass()` is the only predicate a gate should use,
and it returns `false` for `no_baseline` exactly like it does for `fail`. This is the honesty
guarantee ADR-016 §3 is about: a `ColorHash` check never silently passes just because there was
nothing to compare against.

**Baseline bootstrap.** The first lavapipe run for a given `(software item, locale)` finds no
baseline file and every `ColorHash` check on it reports `no_baseline`; `--verify-ui` then writes
`baselines/lavapipe/<locale>.txt` (tab-separated `node_id\thex` lines, sorted, one row per golden
reference on the screen) from what it just measured — self-bootstrapping, but a human still has
to review and commit the result:

```sh
cargo run -p class_c_monitor -- --verify-ui=generated/verification --locales=all
git add -f generated/verification/neurosense-ui/baselines/lavapipe/
git commit -m "Bootstrap lavapipe ColorHash baselines for NeuroSense500"
```

**Refresh** (after an intentional visual change): delete the stale baseline file and rerun the
same command — a fresh bootstrap replaces it. Once a baseline file exists and is committed, every
future lavapipe run on that `(item, locale)` compares against it: an unintended color
regression turns into a real `fail`, an intentional one needs the same delete-and-rebootstrap step
with the diff reviewed like any other change to committed evidence.

**As of this writing, no baseline files are committed in this repository** — `--verify-ui` in CI
therefore bootstraps fresh on every run and `color_hash` never actually gates a regression there
yet. Enabling real Tier-2 enforcement for an application is exactly the two-command bootstrap above,
done once and reviewed like any other evidence commit.

## Obligations and reconciliation

A check that never ran cannot fail. So before anything renders, `enumerate_obligations`
(`crates/trustsc-ui-verify`) derives what the run owes from the compiled screen package and the
requested locales and scenarios, and `reconcile` pairs it with the outcomes by key:
`(screen, node, check, scope, scenario, capture)`.

Which check is owed for which node, per capture (the base capture and each declared scenario
capture):

| Check | Owed for | Captures | Scope |
|---|---|---|---|
| `chrome_color` | `Panel`, `Button`, `CriticalButton`, `TextInput` | all | per locale |
| `ink_containment` | every node but `Panel` | all | per locale |
| `text_contrast` | `Label`, `Button`, `CriticalButton`, `Clock`, `NumericDisplay`, `StatusIndicator`, `TextInput` (may be unmeasured, below) | all | per locale |
| `text_presence` | `Label`, `Button`, `CriticalButton` | all | per locale |
| `region_painted` | `SignalTrace`, `VulkanViewport`, `NumericDisplay`, `Clock`, `TextInput`, `StatusIndicator` (the scene-driven kinds) | scenario only | per locale |
| `golden_bounds` | every `Bounds` golden reference | all | per locale |
| `color_hash` | every `ColorHash` golden reference | all, except scenario captures of a scene-driven node | per locale |
| `extent_equality` | `Bounds` golden references of `Button`, `CriticalButton`, `Image` | all | per locale |
| `tint_composition` | `ColorHash` golden references of `Label` | all | per locale |

A scenario owes two more kinds of obligation, [below](#scenario-evidence): `scenario_binding` per
expectation step and `scenario_capture` per capture marker.

Scope is the locale of the rendered frame, for geometric checks too: each locale is its own frame,
and bounds that hold in one say nothing about another. Only a screen that draws no text at all has
the `locale-free` scope; it is rendered once, whatever the number of locales requested.

The run fails, naming the key, on:

- a **missing** outcome: an obligation with no row;
- a **duplicate** outcome: two rows with one key (a capture label used twice, for instance);
- a **surplus** outcome: a row with no obligation;
- `no_baseline` from any check but `color_hash`;
- no obligation at all.

Two cases do not fail and are listed in the report, never dropped:

- `informational_no_baseline`: `color_hash` with no committed baseline;
- `unmeasured`: `text_contrast` of a `TextInput` with no row, because an empty field has nothing to
  measure. The reconciliation cannot tell this apart from a check skipped by mistake; it is the one
  obligation where that is so.

Obligations follow the request: `--locales=en-US` on a screen approved for `en-US` and `fr-FR` owes
nothing in `fr-FR`, and each report lists it under `locales_not_requested`. Likewise `--scenario`
restricts the scenarios owed.

## Committed verification file (`verification.json`)

```sh
# write it, after an intentional change (never in CI)
cargo run -p class_c_monitor -- --verify-ui=generated/verification --locales=all --bake-verification
```

`generated/screens/<screen-id>/verification.json` is committed beside the screen package
(ADR-016, amendment of 2026-12-04). It records the screen's inputs by digest, its render scopes and
one finding per [obligation](#obligations-and-reconciliation) of the base capture, and holds nothing
that differs between conforming backends.

Every outcome of a passing run is `held`, except `backend_scoped` (`color_hash`), `unmeasured`
(contrast of an empty `TextInput`) and `not_claimed`: `golden_bounds`, `ink_containment`,
`text_presence` or `text_contrast` did not fail on a node without a uniform ground (content beneath
it, or anything over it), where telling ink from ground proves nothing. `extent_equality`,
`tint_composition` and `region_painted` are not owed for such a node at all
([ADR-029](../adr/ADR-029-nested-containers-column-grid-overlay.md) §8). The value of the file is therefore its **structure**: adding a
node, a locale or a check, or changing a package or shader, changes it, so it must be re-baked and
the diff reviewed.

It is **not** a pixel baseline. It holds no pixel, rendered hash or measured value, says nothing
about `color_hash` beyond that the obligation exists, and does not change the
[lavapipe baseline promotion rule](#tier-2-color_hash-exact-lavapipe-only). Scenario captures are
not in it; they have [their own files](#scenario-evidence).

The application declares where the file is with `App::with_verification_file`; the examples build an
absolute path on `CARGO_MANIFEST_DIR`, so the working directory does not matter. `--verify-ui` then
compares it with the bytes it would write. On a difference, or if the declared file is missing, it
says what differs and exits 1. The printed `verification-file` line says what happened:

- `matches`, or `baked`;
- `not compared`: the application declares no file, or the run left out an approved locale. A test
  of `trustsc-ui-verify` requires the file beside every committed screen package.

The application must also pass its screen digest (`App::with_screen_digest`). A failed run bakes
nothing. Entries are rendered one per line, so a review diff reads as a list of obligations.

## Report schema (v1)

`crates/trustsc-ui-verify::emit_report_json` renders `report.json` by hand — no serde in governed
or adapter code, an explicit decision in
[ADR-016](../adr/ADR-016-automated-ui-verification-and-manual-generation.md) §5: fixed key order,
integers only (coverage as parts-per-million, never floats — determinism across platforms), LF
line endings, no trailing whitespace, a trailing newline. Byte-reproducible given identical
inputs, so a report is diffable and can itself be byte-compared like any other evidence artifact.

Top-level fields:

| Field | Meaning |
|---|---|
| `schema_version` | `1` |
| `report_kind` | always `"trustsc-ui-verification"` |
| `tool_name`, `tool_version` | `trustsc-ui-verify`'s own crate identity |
| `software_item`, `safety_class` | from the device's `DeviceContext` |
| `screen_id`, `locale` | which compiled screen and which locale this report captures |
| `surface_width`, `surface_height` | the captured frame's pixel extent (the screen's authored surface) |
| `backend_id`, `device_name` | the rendering backend (`"lavapipe"` when it is; a normalized GPU name otherwise) and the raw Vulkan device name |
| `pixel_format` | always `R8G8B8A8_UNORM` (the offscreen path's fixed capture format) |
| `clock` | the pinned `WallClock` this capture used, ISO 8601 — determinism for `Clock` nodes |
| `screenshot_file`, `screenshot_sha256` | the base capture's PPM filename and its digest |
| `checks[]` | every `CheckResult` — see below |
| `scenario_traces[]` | one row per scripted-scenario step: `scenario_id`, `step_index`, `description`, `expected`, `observed`, `passed` |
| `trace_rows[]` | the REQ → VER → check join — see below |
| `locales_not_requested[]` | approved locales of the screen the run did not ask for |
| `reconciliation` | this locale's [reconciliation](#obligations-and-reconciliation): `obligations` (count) and the keys under `missing`, `duplicate`, `surplus`, `required_without_baseline`, `informational_no_baseline`, `unmeasured` |

Each entry in `checks[]`:

| Field | Meaning |
|---|---|
| `check_id` | `"<node-id>::<check-kind>"`, or `"<scenario-id>::<step-label>::<node-id>::<check-kind>"` for a scenario-step check |
| `node_id` | the compiled node this check ran against |
| `kind` | one of `golden_bounds`, `chrome_color`, `text_presence`, `ink_containment`, `text_contrast`, `color_hash`, `extent_equality`, `tint_composition`, `region_painted` |
| `requirement_id` | the node's `requirement:` property, or `null` for kinds that don't declare one (e.g. `VulkanViewport`) |
| `observation_profile` | `{ id, version }` of the local arithmetic that was run ([ADR-026](../adr/ADR-026-locally-versioned-observation-profiles.md)) |
| `candidate_profile` | only on a check whose profile maps to a shared rule (`tint_composition`): `{ profile { id, version }, check { id, version } }`. Absent otherwise. Not a claim of support |
| `outcome` | `pass`, `fail`, or `no_baseline` (`color_hash` only) |
| `payload` | outcome-specific measured/expected values — shape varies by `kind`, see the worked example below; the three ground-based checks also carry `finding` (`null` on a pass) |

`trace_rows[]` joins governed requirements to their verifications and the concrete checks that
exercised them: `requirement_id`, `verification_ids[]` (from
[`trustsc-governance`](../architecture.md)'s `ComplianceProgram::trace_rows()`), `check_ids[]`
(every `check_id` above whose `requirement_id` matches). This is the row to attach to a VER-xxx
verification case as automated evidence: it names exactly which checks, against exactly which
pixels, exercised exactly which requirement.

### Worked example

Produced by `cargo run -p hello_world -- --verify-ui=generated/verification --locales=en-US` on a
real GPU backend (trimmed to two checks, and predating the ground-based ones and
`observation_profile`; a real report has one entry per applicable check per node):

```json
{
  "schema_version": 1,
  "report_kind": "trustsc-ui-verification",
  "tool_name": "trustsc-ui-verify",
  "tool_version": "0.8.0",
  "software_item": "hello-world-ui",
  "safety_class": "Class B",
  "screen_id": "HelloWorld",
  "locale": "en-US",
  "surface_width": 800,
  "surface_height": 480,
  "backend_id": "nvidia-geforce-rtx-4060-ti",
  "device_name": "NVIDIA GeForce RTX 4060 Ti",
  "pixel_format": "R8G8B8A8_UNORM",
  "clock": "2026-01-01T12:00:00Z",
  "screenshot_file": "screenshot.ppm",
  "screenshot_sha256": "099963ed7405d2effffb1e479496da8fffb8cdcb192bbe67e7fbd5c59c6939b1",
  "checks": [
    {
      "check_id": "hello-world-label::chrome_color",
      "node_id": "hello-world-label",
      "kind": "chrome_color",
      "requirement_id": "REQ-HELLO-001",
      "outcome": "pass",
      "payload": {
        "expected_token": "Theme.Colors.PrimaryAction",
        "expected_rgba": [41, 112, 219, 255],
        "measured_rgba": [41, 112, 219, 255],
        "max_channel_delta": 0,
        "sample_count": 8928
      }
    },
    {
      "check_id": "hello-world-label::color_hash",
      "node_id": "hello-world-label",
      "kind": "color_hash",
      "requirement_id": "REQ-HELLO-001",
      "outcome": "no_baseline",
      "payload": {
        "expected_hex": null,
        "measured_hex": "f022130cea4a377c7b76fb9c251c78860b4600da4824ff5934eee53acd275b9d"
      }
    }
  ],
  "scenario_traces": [],
  "trace_rows": [
    {
      "requirement_id": "REQ-HELLO-001",
      "verification_ids": ["VER-HELLO-001"],
      "check_ids": [
        "hello-world-label::chrome_color",
        "hello-world-label::ink_containment",
        "hello-world-label::text_presence",
        "hello-world-label::golden_bounds",
        "hello-world-label::color_hash"
      ]
    }
  ]
}
```

The example also predates `locales_not_requested` and `reconciliation`.

`color_hash` reports `no_baseline` here because this capture ran on a real GPU backend, not
lavapipe — exactly the Tier-2 honesty behavior described above, not a bug.

## Shared evidence envelope (`--medui-evidence-out`)

```sh
cargo run -p class_c_monitor -- --verify-ui=generated/verification --locales=all \
    --medui-evidence-out=generated/verification/medui-evidence
```

**No committed screen yields an envelope today.** The one mapped check needs a `Label` with a
`ColorHash` golden reference, which no `.medui` source can declare since #188
(`MEDUI-E070`): every compiled screen reports "no obligation of this screen maps to a shared rule"
and writes nothing. What follows describes the derivation, which only a hand-built screen package
reaches until another shared mapping exists.

With `--verify-ui` only, this derives `<dir>/<screen>.medui-evidence.json`: the
`{ obligations, rows }` document of the pinned MedUI `schemas/evidence.schema.json`.

**It makes no cross-implementation claim.** Rows and obligations are scoped to this producer, build
and backend; they pair with nothing another implementation produced, and they are no claim that the
product checks support `MEDUI-PROFILE-RENDERED`.

`artifact` is the digest of the compiled screen's package
([encoding](../dsl/build-integration.md#compiled-screen-package-and-digest)). The application hands
it over with `App::with_screen_digest(medui_screen::GENERATED_MEDUI_SCREEN_DIGEST)`; the adapter
cannot recompute it, so passing the constant of the screen given to `App::new` is the
application's responsibility.

- Only `tint_composition` maps to a shared rule, so only it appears. Every other check result is
  left out and counted (`excluded=` on the printed line). A pass of the envelope says nothing about
  them, or about scenario assertions; the run's exit code does.
- Obligations come from the table of [obligations](#obligations-and-reconciliation), restricted to
  the mapped checks and applied to the captures planned from the locales and selected scenarios,
  never from the results: one per `ColorHash` golden reference of a `Label`, per locale, for the base
  capture and each scenario capture step.
- Row outcomes: pass is `pass`, `no_baseline` is `missing-baseline`, anything else `fail`.
- Nothing is written, and the reason is printed, if the run observed nothing, a check name is
  unknown, obligations and rows do not pair one-to-one, no obligation maps (`hello_world`), or an
  identity is malformed (for example a build outside a git repository, or no screen digest). The exit code of
  `--verify-ui` does not change. An envelope from an earlier run is removed first; a run that stops
  on an error writes none.

Identity fields that are specific to this producer:

| Field | Value |
|---|---|
| `contract` | the `commit` of `medui-conformance.toml` at build time |
| `producer` | `trustsc-ui-verify`, its version, and the git `HEAD` at build time. Uncommitted changes in the built tree are not reflected |
| `artifact` | SHA-256 of `generated/screens/<screen-id>/package.json`, the screen digest |
| `assets` | SHA-256 of each embedded `generated/{fonts,images}/<name>/package.json` (`font/<name>` holds the glyph atlas and the approved text; `image/<name>`) and of each embedded SPIR-V module (`shader/<file>`) |
| `scenario` | `static` for the base capture, else SHA-256 of the Rust `Debug` rendering of the compiled script |
| `capture`, `frame` | `base` or `<scenario-id>/<label>`; always `0`, one rendered frame per capture |
| `configuration` | SHA-256 of `{"backend":…,"format":…,"producerVersion":…,"surface":[w,h]}` |

MedUI 0.3.0 requires the `configuration` token to bind the ink-measurement ground and threshold and
every check parameter. It binds neither the ground, the threshold nor the parameters yet
([#235](https://github.com/Compliatory/TrustSC/issues/235)).

The envelope names the device and the build commit: it is derived, never committed.

CI no longer validates an envelope of a rendered run (since #188): it only requires that the
`class_c_monitor` run writes none. The emitter is still validated against the pinned schema and
aggregated on a hand-built screen with a synthetic frame
(`an_envelope_of_a_hand_built_screen_satisfies_the_pinned_schema`), which is not rendered evidence.
`derived_envelope`, in `crates/trustsc-ui-verify/tests/shared_evidence_profile.rs`, still checks a
rendered envelope (schema, `artifact` equal to the committed screen package, aggregate `pass`) and
must be called by CI again once a committed screen has a mappable obligation.

## Scenarios (ADR-016 §4)

A scenario is a scripted sequence of input events plus state assertions, registered via
`App::with_scenarios` and compiled from TOML at build time
([build integration](../dsl/build-integration.md)'s codegen doctrine — no runtime TOML parsing).
Replay is GPU-free event injection; only `capture` steps render and run the full pixel check suite
against that step's frame, writing `step-<scenario-id>-<label>.ppm` alongside the base screenshot
and prefixing every check's `check_id` with `<scenario-id>::<label>::`. A scenario step's own
expected/observed state assertion (independent of the pixel checks) lands in `scenario_traces[]`.

## Scenario evidence

Each registered scenario has a committed
`generated/scenarios/<scenario-id>/scenario-verification.json`. The application declares the
directory with `App::with_scenario_verification_dir`, and passes the screen digest. The file is
pixel-free and follows the [screen file](#committed-verification-file-verificationjson): compared
by every `--verify-ui` run over all approved locales, written by `--bake-verification` from a
passing run only, and one entry per line. With `--scenario=<id>`, only that file is compared or
written. A test of `class_c_monitor` requires exactly one file per compiled scenario. The id names
the directory as written, so one with other characters than letters, digits, `-` and `_` is refused.

Per scenario and per locale, a run owes:

| `kind` | One per | `held` means |
|---|---|---|
| `binding` | `expect_text`, `expect_status` or `expect_number` step | the bound source held the pinned value at that step |
| `capture` | `capture` marker | the marker was reached, and its frame rendered and checked |
| `rendered` | check of each captured frame | as in the screen file |

Obligations are [reconciled](#obligations-and-reconciliation) like the others: a capture never
reached is a missing outcome.

**Scene-driven nodes.** `NumericDisplay`, `Clock`, `StatusIndicator`, `TextInput`, `SignalTrace`
and `VulkanViewport` draw a data binding or the clock (`trustsc_ui_verify::scene_driven`). In a
scenario capture they owe `region_painted` instead of `color_hash` and `tint_composition`. All of
them count, whether or not the scenario fed them: a script does not say what the application's logic
writes. A binding checks the value handed to the renderer, and `region_painted` only that something
was drawn; neither checks that the drawing shows the value.

**Script rules.** The run also fails, and bakes nothing, on:

- an expectation before the first `advance`;
- a capture name used twice in one script;
- more events queued between two frames than the queue holds (the dropped event fails its step).

**File.** `{ schemaVersion, id, kind: "scenario", inputs, renderScopes, captures, outcomes }`.
`inputs` is the screen file's, preceded by the `scenarioPackage`: SHA-256 of the compiled script,
written one step per line, so any change to its steps, clock or requirement ids needs a re-bake.
The application's own logic and the model it runs are not recorded; a change there shows only if it
changes a finding.

**Determinism.** The same script and clock give the same trace and frames: a test of
`class_c_monitor` replays one scenario twice on one renderer and compares both (it needs a Vulkan
device, and is skipped without one).

## Manual generation (ADR-016 §7)

The user manual is generated in two stages, so that what it shows cannot drift from what the
device renders.

```sh
# 1. in-app: per locale, the base screen and every scenario capture, plus capture-index.json
cargo run -p class_c_monitor -- --manual-capture=generated/manual-capture --locales=all
# 2. host tool: numbered callouts, PNG encoding, Markdown
cargo run -p trustsc-manual-gen -- generate examples/class_c_monitor/manual.toml \
    generated/manual-capture/neurosense-ui generated/manual/class_c_monitor
```

`--manual-capture` accepts the same `--locales` and `--scenario` flags as `--verify-ui`, is
exclusive with it and with `--headless-smoke`, and fails if a replayed scenario fails.
It first removes the indexes an earlier run left for this software item and the captures they list,
so the generator only ever sees the captures of the latest run.
`capture-index.json` lists the screen id, locale, surface extent, backend, every compiled node
(id, bounds, resolved approved label and status-state labels, requirement id) and every capture.

`manual.toml` declares the locales (title, introduction, the phrase introducing status states) and
the sections. Each section names a capture (`base`, or `<scenario-id>/<capture-label>`), the node
ids to call out in numbering order, and per-locale heading, body and one description per callout.
`image_scale_divisor` optionally box-filters captures by an integer factor to keep the stored
(uncompressed) PNGs small. The tool refuses unknown nodes or captures, missing or extra
descriptions, and a captured locale the manual does not declare.

Regenerating into an existing directory removes the images the previous manual embedded and the
manual of any locale the recipe no longer declares; other files are left alone.

The prose is host documentation, outside the approved-string boundary; on-screen wording quoted in
the legends comes from the approved strings.

The committed `generated/manual/class_c_monitor/` is the **lavapipe** rendering, which CI
regenerates and byte-compares. A run on another backend differs in antialiasing, so do not commit
its output: after an intentional change, take the `user-manual-regenerated` artifact of the CI run
and commit that. A Mesa upgrade on the CI image can require the same refresh.

## CI

`.github/workflows/ci.yml` installs lavapipe, then runs `hello_world` and `class_c_monitor`
through `--verify-ui --locales=all`, which compares both committed `verification.json` files, and
uploads
`generated/verification/` as the `ui-verification-evidence` artifact — always, even on failure, so
a red build still has the full report/screenshot set to inspect. Replay the same checks locally
with the commands in [AGENTS.md](../../AGENTS.md#commands)'s CI-replay block.
