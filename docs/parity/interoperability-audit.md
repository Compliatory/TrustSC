# MduX and TrustSC interoperability audit

Audit of 2026-12-05, step 1 of three (then a differential CI test, then a common reference screen in
MedUI). Epic: [#227](https://github.com/Compliatory/TrustSC/issues/227). It records divergences; it
fixes none, and it is not a conformance claim.

| Input | Commit |
|---|---|
| MduX `develop` | `83eab2d9e6e5626419f651c582b08140284b519b` |
| TrustSC `main` | `0a44480` |
| MedUI (pinned by both, `0.3.0-rc.1`) | `9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb` |

**Answer: the two projects share the language contract and the nested layout arithmetic that was
tried, and almost nothing else.** No bake recipe, compiled package, scenario or theme render is
interchangeable.

## Summary matrix

"Fix" names who changes: TrustSC, MduX, or **MedUI** (settle in the shared contract first). No
difference is classified as intentional: each one conflicts with the goal until a maintainer decides
otherwise.

| # | Area | Result | Fix | Issue |
|---|---|---|---|---|
| 1 | `.medui` free layout, trailing comments, member order | TrustSC refuses | TrustSC | [#214](https://github.com/Compliatory/TrustSC/issues/214) |
| 2 | Product text, image, template, charset resources | TrustSC tools accept only built-ins | TrustSC | [#215](https://github.com/Compliatory/TrustSC/issues/215) |
| 3 | Bake recipes, all kinds | mutually unreadable | TrustSC or MedUI (decision) | [#216](https://github.com/Compliatory/TrustSC/issues/216) |
| 4 | Source assets | images refused both ways | TrustSC | [#217](https://github.com/Compliatory/TrustSC/issues/217) |
| 5 | Compiled packages and reports | mutually unreadable | MedUI | [#218](https://github.com/Compliatory/TrustSC/issues/218) |
| 6 | Interaction scenarios | mutually unreadable | TrustSC or MedUI (decision) | [#219](https://github.com/Compliatory/TrustSC/issues/219) |
| 7 | Command lines, diagnostic output, tool set | differ | TrustSC, partly decision | [#220](https://github.com/Compliatory/TrustSC/issues/220) |
| 8 | Diagnostic code, position or value domain on the same source | differ | TrustSC / MedUI | [#221](https://github.com/Compliatory/TrustSC/issues/221) |
| 9 | Refusals only TrustSC makes | MduX compiles the source | MedUI | [#222](https://github.com/Compliatory/TrustSC/issues/222) |
| 10 | Theme token colours | 4 of 8 differ | MedUI | [#223](https://github.com/Compliatory/TrustSC/issues/223) |
| 11 | Button and bound text rendering | differ visibly | MedUI | [#224](https://github.com/Compliatory/TrustSC/issues/224) |
| 12 | Input: keyboard activation, repeat, edge delete | differ | MedUI (and MduX) | [#225](https://github.com/Compliatory/TrustSC/issues/225) |
| 13 | Verification checks and evidence envelopes | not comparable | MedUI | [#226](https://github.com/Compliatory/TrustSC/issues/226), [#183](https://github.com/Compliatory/TrustSC/issues/183) |
| M1 | `layout: Horizontal` (in the contract) | MduX refuses (`MEDUI-E016`) | MduX | [draft](upstream-drafts.md) |
| M2 | Repeated layout line, unknown layout entry, missing padding | MduX accepts | MduX / MedUI | [draft](upstream-drafts.md) |
| M3 | Identifier outside the contract's characters (`a.b`) | MduX accepts | MduX | [draft](upstream-drafts.md) |
| M4 | `StatusIndicator` state and colour counts differ | `mdux-meduic` internal error `MEDUI-E000` | MduX | [draft](upstream-drafts.md) |
| M5 | Button label contrast 1.46:1 and 2.31:1, unreported by `mdux-verify-ui` | MduX | MduX | [draft](upstream-drafts.md) |

Same on both, as tried:

- The MedUI pin, version, capabilities, `positions = "full"` and the two profile claims.
- Each project's own shared-corpus gate passes at the pin.
- Component names, theme token names and the severity of the shared diagnostic codes.
- Local extensions `Column`, `Grid`, `Overlay`; one image-only nested screen solves to the same eight
  node ids, order and rectangles.
- 48 of 90 probes give the same verdict, codes and positions.
- Raw font files, MduX GLSL, TrustSC SPIR-V and MduX safetensors weights are usable by the other side.

## How it was run

[`scripts/interop/run.py`](../../scripts/interop/run.py) feeds each project's inputs to the other's
tools and compares the result with the committed record
[`expected.json`](../../scripts/interop/expected.json); [`pins.toml`](../../scripts/interop/pins.toml)
holds the commits and [`probes.py`](../../scripts/interop/probes.py) the probe sources. Every result
under "Tested" below is in that record unless it says "by hand".

```bash
git clone <MduX> mdux && git -C mdux checkout 83eab2d9e6e5626419f651c582b08140284b519b
git clone https://github.com/Compliatory/MedUI medui && git -C medui checkout 9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb
cmake -S mdux -B mdux-build -G Ninja -DCMAKE_CXX_COMPILER=g++ -DCMAKE_BUILD_TYPE=Release \
      -DMDUX_BUILD_EXAMPLES=ON -DMDUX_BUILD_TESTS=ON -DMDUX_BUILD_PREVIEW=ON
cmake --build mdux-build   # all targets, as for this audit; the script rebuilds what it calls
python3 -I scripts/interop/run.py --mdux-source mdux --mdux-build mdux-build --medui medui
```

MduX was built from a separate clone with GCC 16.1.0 and CMake 4.2.3 (its CI uses CMake 4.3.6);
`ctest` passed 999 of 999 with the build-cache test excluded and `MEDUI_CONFORMANCE_DIR` set. On
the TrustSC side, the three shared-corpus tests passed.

## Tested

### `.medui` sources

All 15 MduX sources, 6 TrustSC sources, 27 shared-corpus sources and 90 probes went through both
`medui-check` tools. `mdux-medui-check` without a recipe does not check keys or resources;
`trustsc-medui-check` always does, against built-in packages. So:

- All 9 MduX sources that MduX accepts are refused by TrustSC, on resources (`E031`, `E035`,
  `E053`; #215).
- Of the 6 MduX `rejected-*` fixtures, 5 stop in TrustSC at `MEDUI-E010@2:5` on member order, before
  their intended error (#214); the sixth stops on a text key.
- All 4 TrustSC example screens are accepted by `mdux-medui-check` (resources unchecked).
- Corpus verdict differences between the two tools come from resources, not from the compilers: each
  compiler's own harness supplies the case inputs and passes.
- On one corpus case (`safety-critical-already-required`) `mdux-medui-check` reports `MEDUI-E012`
  and `MEDUI-E030`, `trustsc-medui-check` only the first: the number of findings per source can
  differ too (probe `critical-open-source` is similar).
- `nested-containers.medui` (a TrustSC parser fixture, never compiled) is refused by MduX with
  `MEDUI-E051` at `mark`. TrustSC's tool stops on resources first, so its layout verdict is unknown.

Refused by TrustSC, compiled or accepted by MduX:

| Probe | TrustSC | Class |
|---|---|---|
| `two-fields-per-line`, `component-one-line`, `brace-on-next-line` | `E010` | TrustSC |
| `comment-trailing`, `sc-same-line` | `E010` | TrustSC |
| `surface-before-layout`, `layout-after-node` | `E010` | TrustSC |
| `field-repeated` | `E010` | MedUI |
| `layout-repeated`, `layout-unknown-entry`, `layout-no-padding`, `surface-repeated` | `E010`, `E013`, `E012` | MedUI / MduX |
| `empty-screen`, `row-empty` | `E012` | MedUI |
| `requirement-empty`, `source-empty` | `E033` | MedUI |
| `sc-cv-empty`, `sc-no-argument` | `E071`, `E010` | MedUI |
| `status-count-mismatch` | `TRUSTSC-X004` | MedUI |
| `overlay-covers-critical`, `overlay-covers-golden` | `TRUSTSC-X008` | MedUI |
| `image-size-mismatch` | `TRUSTSC-X003` (`mdux-meduic`: `MEDUI-E002`) | MedUI |
| `charset-product-name`, `max-length-over-u16` | `E053`, `E033` | TrustSC / MedUI |
| `identifier-dot` | `E033` | MduX |

Accepted by TrustSC, refused by MduX: `layout-horizontal` (MduX), `identifier-digit-first` (MedUI;
the contract does not forbid a leading digit).

Both refuse, differently: see the table in #221.

Both accept, among others: `minimal`, `no-surface`, `tabs`, `crlf`, `comment-own-line`,
`layout-trailing-semicolon`, `overlay-covers-button`, `sc-twice`, `sc-cv-repeated`. Both refuse a
byte-order mark.

### Recipes, assets and committed documents

- 13 MduX recipes with a TrustSC counterpart: all refused while parsing. The scenario recipe has no
  TrustSC tool.
- 13 TrustSC fixtures and scenarios: all refused by the MduX tool. `manual.toml` has no MduX tool.
- Images: QOI refused by `trustsc-image-baker`, PPM by `mdux-imagebake`.
- Fonts: each rasteriser accepts the other's TrueType file. Atlases and metrics were not compared;
  [ADR-030](../adr/ADR-030-script-support-and-locale-approval.md) records that pen rounding differs
  (read, not run).
- Shaders: both directions bake, from different source forms (GLSL against SPIR-V).
- Models: `trustsc-ml-baker import` reads both MduX safetensors files, and the ECG architecture
  rewritten by hand as a TrustSC recipe bakes. Inference outputs were not compared.
- `mdux-screenemit` refuses all four TrustSC screen packages (`SCP003`).
- `trustsc-screen-baker verify` on the three MduX screens (recipe rewritten) fails on resources.

### Contract and tables

`grammar.json` of each project equals its tool's output. Differences:

| Item | MduX | TrustSC |
|---|---|---|
| `Row`/`Column`/`Grid` `spacing` | `Size` | `Pixels` (the contract says size or `Fill`) |
| `TextInput.charset` | identifier, product table | `AsciiText` only |
| `TextInput.max_length` | number | 1 to 65535 |
| Named values listed | no `layout`, `charset`, `cv_check` | listed |
| Codes | `MEDUI-E000` to `E002` | `TRUSTSC-X001` to `X008` |

| Theme token | MduX RGB | TrustSC RGB |
|---|---|---|
| `TopbarBackground` | 0.82 0.84 0.86 | 0.06 0.09 0.16 |
| `Title` | 0.10 0.12 0.16 | 0.94 0.96 1.00 |
| `Fault` | 0.86 0.20 0.18 | 1.00 0.42 0.38 |
| `PrimaryAction` | 0.16 0.44 0.86 | 0.14 0.40 0.80 |

The theme values are extracted from the two source tables by the script. TrustSC changed them in
`6a07407` (#62).

### Rendering and evidence (by hand, lavapipe, not in the record)

`mdux-verify-ui --screen=generated/screen/endoscope-monitor --locales=all` passed 44 obligations and
wrote an envelope of 32 rows that validates against the MedUI `evidence.schema.json`.
`endoscope_monitor --verify-ui` passed and wrote no envelope. The two screens are equivalents, not
the same source ([evidence-comparison.md](evidence-comparison.md)).

In the en-US frames, MduX draws button faces pale with the label in the face tint at the top-left
(FREEZE 1.46:1, HALT 2.31:1, measured from the dominant pixel and the most distant one); TrustSC
draws opaque faces with centred paired labels. An unbound `SignalTrace` is a filled green field in
MduX and a line in TrustSC; the harness states differ too, so this is an observation, not a
classified difference.

## From reading only

Not executed against a running window:

- MduX `resolvePress()` takes coordinates only and the monitor example uses Tab and Enter to focus
  the text field: no keyboard activation of buttons. TrustSC has it (#213, tested by its own suite).
- MduX's GLFW adapter drops every key repeat; TrustSC forwards repeats of keys other than Enter.
- MduX refuses a delete at an edge; TrustSC accepts it as the shared I06 vectors require
  ([ADR-027](../adr/ADR-027-bounded-input-and-critical-action.md)).
- Both queue 64 events, bound the coordinate ratio at 4096 and activate on release.
- Neither project claims `MEDUI-PROFILE-INTERACTION`.

## Not covered

- Runtime behaviour in a window: no pointer or key input was injected; touch.
- Compiled geometry beyond one image-only screen and the corpus layout cases; text budgets across
  the two shapers; per-glyph metrics and atlas pixels.
- Probes run through `mdux-meduic` are only the ten in the record; every other "MduX accepts" is
  from `mdux-medui-check`, which skips keys and resources.
- ML inference equality, draw-list vertex bits beyond what
  [ADR-028](../adr/ADR-028-governed-draw-list-and-tessellated-primitives.md) records.
- Scenario replay semantics, `mdux-preview` against `trustsc-medui-studio`, user-manual generation.
- Audit trail, Vulkan SC modules, governance and risk APIs, SDF documents, JSON Schemas under
  `docs/`, build integration (CMake against `build.rs`).
- Platforms other than Linux; GPUs other than lavapipe; MduX with MSVC or Clang.
- Diagnostic codes that need a broken or missing file (`E003`, recipe errors) and the MduX
  tool-local codes.

## Step 2: the differential CI job

Run `scripts/interop/run.py` as a job of its own.

- **Pin** everything in `pins.toml`: the MduX and MedUI commits; build MduX in the `gcc:16.1.0`
  container with CMake 4.3.6 as its CI does; TrustSC is the checkout under test. The script refuses
  a checkout that is not at its pin, a modified MduX or MedUI checkout and a build directory of another source,
  and it rebuilds the tools it calls on both sides before comparing. Also pin Python 3.11 or later (`tomllib`).
- **Build MduX** with `-DMDUX_BUILD_TESTS=OFF -DMDUX_BUILD_EXAMPLES=OFF` and only the targets the
  script calls: `mdux-medui-check mdux-meduic mdux-textbake mdux-imagebake mdux-mlbake
  mdux-shaderbake mdux-scenariobake mdux-screenemit`. Checked here: 295 steps, 59 s with `-j4` on a
  24-core desktop, no SpecLab fetch, no Vulkan device used, same results. A build of all targets
  renders screens and needs a device. `libvulkan-dev` is expected for configuration (not tested
  without it).
- **Cache** the MduX build directory under a key of the MduX commit, compiler and CMake version: it
  changes only when a pin changes.
- **Cost**: the comparison itself takes a few seconds once both sides are built. A cold job adds the MduX
  targets (a few minutes expected on a hosted runner, not measured) and `cargo build --locked
  --workspace`; a warm one is about the TrustSC build.
- **Gate**: any difference from `expected.json` fails. A change that closes a divergence updates the
  record in the same pull request with `--update`, so the diff shows what closed. Run it on pull
  requests and, weekly, against the MduX and MedUI branch heads as a non-blocking report.
- **Later**: add the rendered frames and the two evidence envelopes (lavapipe), and replace the two
  equivalent screens with step 3's common screen.
- The record holds messages and package digests of both sides, so a harmless rewording also needs an
  update. If that proves noisy, compare codes only.
