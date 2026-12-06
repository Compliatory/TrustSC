# MduX and TrustSC interoperability audit

Audit of 2026-12-05, step 1 of three (then [a differential CI test](#the-ci-job), then a common
reference screen in MedUI). Epic: [#227](https://github.com/Compliatory/TrustSC/issues/227). It records divergences; it
fixes none, and it is not a conformance claim.

| Input | Commit |
|---|---|
| MduX `develop` | `83eab2d9e6e5626419f651c582b08140284b519b` |
| TrustSC `main` | `0a44480` |
| MedUI (pinned by both, `0.3.0-rc.1`) | `9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb` |

> **Pins moved, 2026-12-05.** The table above and the commands below are what the audit was run on.
> [`pins.toml`](../../scripts/interop/pins.toml) then named MduX
> `df479154d305b80f39b1dbdba78ae2360745af9b` and MedUI `401bdcb69fab413f2926e2965c54d231cff2df3f`
> (`v0.3.0-rc.2`, now also tagged `v0.3.0`). The comparison was rerun there: the only results that
> differ are the two conformance manifests (commit and version label), which still agree, so no
> divergence was closed or added. Reading the new contract text found one gap the probes do not
> observe, in TrustSC's evidence envelope ([#235](https://github.com/Compliatory/TrustSC/issues/235)).
>
> **MduX moved to `v0.9.0`, 2026-12-06** ([#251](https://github.com/Compliatory/TrustSC/issues/251)).
> The pin is the merge `3c9405b833897f44320728c86108fa738db740fc`, whose own MedUI pin is the same
> `401bdcb`. The release changes no code, only its version, changelog and regenerated reports; all
> 235 probes equal the record, which did not change. MduX `develop` also has keyboard operation, which
> no probe observes, so it is not pinned.

> **MedUI moved to the `0.4.0` candidate, 2026-12-06** ([#237](https://github.com/Compliatory/TrustSC/issues/237)).
> The MedUI pin is now `0872dfa7e493b474b02005b7d25ec810252dec33` (MEDUI-DEC-009 to 018), the one of
> `medui-conformance.toml`. **The two sides no longer pin the same contract:** MduX `v0.9.0` pins
> `401bdcb` in its own manifest (`pins.toml` documents that as `own_medui_commit`, and `run.py`
> refuses a MduX checkout whose manifest names another commit). The comparison runs the corpus of
> the TrustSC pin through both tools, because that is the contract TrustSC claims and the newer
> one; MduX's lag is therefore visible as differences instead of being hidden by an old corpus.
> The probes went from 235 to 335: the 100 new corpus sources. 66 of them differ, and 34 agree.
> Each difference names its cause: MduX behind the contract (44 probes,
> [#257](https://github.com/Compliatory/TrustSC/issues/257)), TrustSC refusing or misreporting what
> the contract pins ([#238](https://github.com/Compliatory/TrustSC/issues/238),
> [#239](https://github.com/Compliatory/TrustSC/issues/239),
> [#240](https://github.com/Compliatory/TrustSC/issues/240), the text budget
> [#247](https://github.com/Compliatory/TrustSC/issues/247)) and a source that names resources the
> TrustSC tool does not know ([#215](https://github.com/Compliatory/TrustSC/issues/215)). A probe
> can have several causes. No existing probe changed except TrustSC's manifest (commit and version
> label). Decision, to revisit when MduX re-pins: the corpus follows TrustSC's pin, never MduX's.
> The probes recorded under #247 are the six text-budget sources and `integer-limits`, run through
> the tools' command lines, which take no case `inputs`; they keep their record. The budget itself
> is judged in the shared-conformance test since #247 (ADR-010 amendment of 2026-12-06): MduX v0.9.0
> compares each locale alone, TrustSC and the contract take the worst case over the locales.
> Not rerun: the manual `scripts/interop/reference.py` (the `reference` probes of the job equal the
> record).

> **Input, rendering and evidence are probed, 2026-12-06** ([#253](https://github.com/Compliatory/TrustSC/issues/253)).
> The 335 probes became 352 with `run.py --render`: seven `rendered`, five `evidence` and five
> `input` probes, each classified in the record. What they observe, and what they leave out, is
> under ["Rendering, evidence and input in the record"](#rendering-evidence-and-input-in-the-record).
> Nothing in the matrix changed: #224, #225 and #226 now have a probe that shows them, and one new
> cause each for the clear colour ([#264](https://github.com/Compliatory/TrustSC/issues/264)) and for
> scenarios that cannot carry input ([#265](https://github.com/Compliatory/TrustSC/issues/265)).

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
| 14 | Compiled node order of container backgrounds (found by step 3) | differs | MedUI (decision) | [#231](https://github.com/Compliatory/TrustSC/issues/231) |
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

Both refuse, differently: see the table in #221, to which the record also assigns `bom`,
`container-depth-5`, `layout-unknown-kind` and `no-layout`.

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

### Rendering, evidence and input in the record

[`run.py --render`](../../scripts/interop/run.py) (the job passes it; lavapipe) bakes the common
[reference screen](reference-screen/README.md) with the MduX tools, renders it with `mdux-verify-ui`
and with TrustSC's `reference_screen --verify-ui`, and compares what does not depend on a glyph
rasteriser or a driver's edges. The `input` section needs no device.

| Section / probe | Observes | Result at the pins | Issue |
|---|---|---|---|
| `rendered / frame size` | the two frames | 960 x 540 on both | agree |
| `rendered / logo pixels equal the source image` | the 144 x 48 logo region against its PPM | equal on both | agree |
| `rendered / dominant colour of topbar-background`, `patient-bar-background` | the colour of most pixels of the two backed rows | MduX `#d1d6db`, TrustSC `#0f1729` | [#223](https://github.com/Compliatory/TrustSC/issues/223) |
| `rendered / dominant colour of acknowledge`, `critical-action` | the face of each button | MduX a dark tint (`#0a1c37`, `#370d0c`), TrustSC an opaque face (`#2466cc`, `#ff6b61`) | [#224](https://github.com/Compliatory/TrustSC/issues/224) |
| `rendered / surface margin colour` | the pixel outside every node | MduX black, TrustSC `#1f2e59` | [#264](https://github.com/Compliatory/TrustSC/issues/264) |
| `evidence / envelope rows` | what each tool writes with `--medui-evidence-out` | MduX 32 rows (all `pass`, equal to `expected/mdux-rows.json`); TrustSC none, "no obligation of this screen maps to a shared rule" | [#226](https://github.com/Compliatory/TrustSC/issues/226) |
| `evidence / obligations mapped to a shared rule`, `observation profiles used`, `findings by outcome`, `obligation table` | the obligations behind the envelope | MduX 48 obligations, `mdux.local/*` profiles, four `(node, check)` pairs map to R01 and R03; TrustSC 124, `trustsc.local/*`, none maps | [#226](https://github.com/Compliatory/TrustSC/issues/226) |
| `input / pointer press at the pixel mdux resolves for <node>` | the pixel `mdux-scenariobake` resolves a `pointer` directive to (the node's centre), given to TrustSC's `resolve_press` through `reference_screen --input-probe` | TrustSC resolves each of `acknowledge`, `critical-action`, `patient-id` to that control | agree |
| `input / scenario input directives` | which `pointer`, `key`, `text` and `focus` directives `mdux-scenariobake` bakes, and the event kinds of TrustSC's scenario schema | MduX bakes them (`key Tab` is refused: Tab is not a `KeyCode`); TrustSC's kinds are results of input resolution, no pointer or key | [#219](https://github.com/Compliatory/TrustSC/issues/219), [#265](https://github.com/Compliatory/TrustSC/issues/265) |
| `input / keyboard operation of buttons` | whether MduX's `Screen.cppm` has `KeyboardOperator`; TrustSC's focus order on the screen | MduX `v0.9.0` has none; TrustSC `patient-id, acknowledge, critical-action` | [#225](https://github.com/Compliatory/TrustSC/issues/225), [#249](https://github.com/Compliatory/TrustSC/issues/249) |

**Why only these frame observables.** A frame holds three kinds of pixel. The flat fills and the
logo's texels are exact on any driver. Glyph and edge pixels depend on the rasteriser and on the
driver's coverage arithmetic: they stay out of the record, as does whatever a bound widget draws,
because the two verification harnesses feed different values. In the same frame MduX paints the
unbound `NumericDisplay` as one solid field and draws no clock or status text, the text input is
invisible, and TrustSC draws the digit `0`, the time, `NOMINAL` and a grey field. That is a
difference of harness state, an observation and not a classified difference (the audit said the same
of an unbound `SignalTrace`). The per-obligation outcomes of the two tools, and a side-by-side of
the frames, stay with [`reference.py`](../../scripts/interop/reference.py) (manual). The recorded
colours are those of lavapipe; another driver rounds a blended face (`acknowledge`,
`critical-action`) at most by a unit, which would show as a changed result to review, not as a
silent pass.

**The pointer probe is half a differential.** MduX has no command line that hit-tests: its
`resolvePress()` is a library function used by its example loop. The probe therefore takes the one
thing a tool does expose, the pixel MduX resolves for a node, and applies TrustSC's resolution to
it. It shows that the pixels MduX names for the controls are pixels TrustSC resolves to the same
controls; it does not observe MduX's own hit-testing, release-to-activate, or occlusion. The
`TrustSC --input-probe` mode prints the control per point and the focus order, and does nothing
else.

**Shared scenario.** Neither scenario can run on the other side (#219), and TrustSC's cannot say
"press here" at all (#265). A scenario both could replay does not exist, so the pointer and keyboard
behaviour of the two replays is not compared; only the pixels above are.

## From reading only

Not executed against a running window:

- MduX `resolvePress()` takes coordinates only and the monitor example uses Tab and Enter to focus
  the text field: no keyboard activation of buttons. TrustSC has it (#213, tested by its own suite).
  The probe `input / keyboard operation of buttons` now shows the absence at the pin (see below for
  what `develop` does and why it is not probed).
- MduX's GLFW adapter at the pin drops every key repeat. At `develop` it forwards those of caret
  movement, deletion and Enter (marked); TrustSC now does the same, and drops the repeat of a
  character, Space, Tab and Escape (#249).
- MduX refuses a delete at an edge; TrustSC accepts it as the shared I06 vectors require
  ([ADR-027](../adr/ADR-027-bounded-input-and-critical-action.md)).
- Both queue 64 events, bound the coordinate ratio at 4096 and activate on release.
- Neither project claims `MEDUI-PROFILE-INTERACTION`.
- Line breaking of wrapped static text (MEDUI-DEC-012, [#246](https://github.com/Compliatory/TrustSC/issues/246)):
  MduX `breakLines` (v0.9.0) refuses a wrapped value that begins with a space (`WrapMalformed`) and
  breaks after a hyphen that is not the first scalar of its piece, whatever precedes it (`a<TAB>-bc`).
  TrustSC follows the contract: it keeps leading spaces, turns a text of spaces into one empty line
  and breaks after a hyphen only between two word scalars. No probe feeds a wrapped text to both
  tools, so the differential cannot see it; the MduX side is the MduX defect that is fixed in MduX.

### Keyboard operation: what only MduX `develop` shows

MduX `develop` (`2d6cfb4`, MduX#433; the pin `3c9405b` is the `v0.9.0` tag and has none of this) adds
`KeyboardOperator` and changes the example loop. Read from its source, ADR-018 amendment and
changelog; **not executed**, and not probed, because MduX's keyboard behaviour is reachable only
through its C++ library and example loop (`KeyboardOperator`, `FieldEditor::handleKey`, the GLFW
adapter) or through `mdux-verify-scenario`, which replays one committed example app. No MduX tool
takes keys and reports what they did, so the harness has nothing to run against `develop` that it
could not equally run against the pin. The pin check (`own_medui_commit`, exact commit, clean
checkout) is untouched.

- Tab visits, in compiled node order, every `Button`, `CriticalButton` and `TextInput` of which a
  pointer can reach at least one pixel; nothing is focused at start; Shift+Tab goes backwards (an
  MduX addition).
- An unmodified, non-repeat Enter down on a button arms it; the Enter up activates it if that press
  armed it and it is still focused and eligible. Enter on a `TextInput` yields one `KeyboardCommit`.
  Space activates nothing. A pointer release, focus change, cancellation, focus loss, removal,
  ineligibility or a dropped batch withdraws the arm; the key never touches `PressLatch`.
- A primary press focuses the `TextInput` it hits and clears focus anywhere else. Enter no longer
  focuses the monitor's patient field.
- `KeyEvent` gains `repeat` and `modified`; the GLFW adapter forwards repeats except of focus
  traversal and Escape. This changes the "MduX drops every repeat" half of #225. The scenario format
  records neither flag.
- Navigation and deletion at an edge are consumed and change nothing, which is TrustSC's behaviour
  and the I06 vectors' (the third half of #225 closes at `develop`).

Decided in #249, each against MEDUI-PROFILE-KEYBOARD first (ADR-027, "Alignment with the MedUI
keyboard profile"):

| MduX `develop` behaviour | Profile | TrustSC |
|---|---|---|
| Tab traversal in node order over what a pointer reaches, none focused at start | K01 | already so |
| Shift+Tab backwards | silent (MduX addition) | kept as it was since #83, **maintainer decision** whether to keep it or propose it to MedUI; not claimed |
| Enter down arms, up activates, `Space` nothing | K02 | already so |
| repeat or modified Enter down does nothing; modified release withdraws the arm | K02 | **changed** (`InputEvent::Key` has `repeat`, `modified`; Shift counts, as in MduX) |
| every pointer-arm cancellation, and a pointer release, clears the key arm | K02 | **changed** (the pointer release did not) |
| Enter on a `TextInput`: one commit, on the way down; none under overflow | K03, I04 | **changed** (overflow did not suppress it) |
| a press focuses the `TextInput` it hits, otherwise clears focus | I06 | already so |
| repeat forwarded for caret movement and deletion; not for traversal or Escape | I06 | **changed** (characters, Space, Tab and Escape repeats are now dropped) |
| delete at an edge is a no-op | I06 | already so |
| two physical Enter keys: the first owns the press (`EnterKeyOwner`) | silent | not done; the adapter cannot tell the keys apart |
| `endoscope-monitor-basics` re-baked with a pointer press | n/a | nothing to align: TrustSC's scenario format has no key or pointer events (#265), and `examples/endoscope_monitor` has no scenario and never used Enter to focus the field |

The keyboard replay probe is **not added**: no MduX tool takes keys and reports their effect, and
the pin (`v0.9.0`) has no keyboard operation, so a probe could only restate the existing
`input / keyboard operation of buttons`, which already flips when the pin gains MduX#433 (the weekly
run with `--any-commit` against `develop` shows that flip as a changed result). Adding one means
changing the MduX pin or running MduX's own tests, which is outside this change. TrustSC's side is
covered by the 32 shared vectors, which MduX can run too once it adopts the profile.

## MduX's known limits and TrustSC's position

The `v0.9.0` changelog of MduX has a "Known limits" list. Each item below is checked against the
changelog, the cited MduX issue (all six were open and without comments on 2026-12-06), the MedUI
`0872dfa` contract and the record in [`expected.json`](../../scripts/interop/expected.json)
([#252](https://github.com/Compliatory/TrustSC/issues/252)). The rule that applies to all of them is
[ADR-032](../adr/ADR-032-alignment-with-medui-and-mdux.md): MedUI first, MduX where MedUI is silent,
and a defect of MduX is fixed in MduX, not reproduced here. So for each item TrustSC does not copy
the limit; the row says what TrustSC does meanwhile, which probe shows it, and which TrustSC issue
owns whatever is left. Nothing here changes an outcome, and nothing was posted to MduX or MedUI.

| MduX limit | Does TrustSC share it? | Probe or record | TrustSC issue | Needs a maintainer decision |
|---|---|---|---|---|
| [#428](https://github.com/Compliatory/MduX/issues/428) unreadable text passes `mdux-verify-ui` | No: a contrast check exists, but it is a local one | none (no probe measures contrast) | [#242](https://github.com/Compliatory/TrustSC/issues/242) | Whether to claim `MEDUI-PROFILE-LEGIBILITY` |
| [#425](https://github.com/Compliatory/MduX/issues/425) `layout: Horizontal` refused; repeated and unknown header entries accepted | No, on both halves | `layout-horizontal`, `layout-repeated`, `layout-unknown-entry`, `layout-no-padding`, `surface-repeated` | [#257](https://github.com/Compliatory/TrustSC/issues/257) (MduX behind the contract); the record still names #227 and #222 | No |
| [#426](https://github.com/Compliatory/MduX/issues/426) identifiers accept `.` and refuse a leading digit | No, on both halves | `identifier-dot`, `identifier-digit-first` | [#221](https://github.com/Compliatory/TrustSC/issues/221) | No |
| [#427](https://github.com/Compliatory/MduX/issues/427) internal error on invalid sources; `MEDUI-E002` for an image size | No internal error; two TrustSC codes are still local | `status-count-mismatch` (both sections), `requirement-empty`, `source-empty`, `image-size-mismatch` | [#239](https://github.com/Compliatory/TrustSC/issues/239) | No |
| [#420](https://github.com/Compliatory/MduX/issues/420) `InkContainment` misses faint edge texels | The measurement is shared; the failure is not | none | [#226](https://github.com/Compliatory/TrustSC/issues/226) | Which side owns a tolerance (MduX's question) |
| [#422](https://github.com/Compliatory/MduX/issues/422) mapping of `InkContainment` to shared R02 | No: TrustSC maps nothing to R02 | `evidence / envelope rows` | [#226](https://github.com/Compliatory/TrustSC/issues/226) | Whether to evaluate R02 separately |
| [#401](https://github.com/Compliatory/MduX/issues/401) vi-VN and ru-RU are drafts | Yes | none | [#184](https://github.com/Compliatory/TrustSC/issues/184) | A native reader |
| Layout containers are local extensions | No: the contract defines them and TrustSC has dropped the label | `layout / container_layout` and the container sources of `medui` | [#257](https://github.com/Compliatory/TrustSC/issues/257), [#240](https://github.com/Compliatory/TrustSC/issues/240) | No |

### MduX#428: contrast is not a check

MduX says `mdux-verify-ui` reports button labels at 1.46:1 and a title at 1.27:1 as passing. TrustSC
does not have that limit: `text_contrast` (`trustsc.local/text-contrast` version 1, a provisional
minimum of 4.5:1 on drawn pixels, [ADR-026](../adr/ADR-026-locally-versioned-observation-profiles.md)
section 2.7) fails a label under it, and a button label is paired with its face so that the pair
passes (#191, `button_label_contrast.rs`). Two things keep this from being an advantage to claim:

- No probe observes it. The `rendered` probes record flat fills and the logo only, because glyph
  pixels depend on the rasteriser. The figures of MduX#428 were measured on MduX's palette, and
  [#223](https://github.com/Compliatory/TrustSC/issues/223) is open because MduX's token values
  cannot reach 4.5:1 for every pair: TrustSC passes partly because its own token values differ. That
  is a divergence, not a merit. TrustSC's result for the title-on-clear-colour case of MduX#428 was
  not measured here, and the clear colour differs anyway ([#264](https://github.com/Compliatory/TrustSC/issues/264)).
- The shared place is `MEDUI-PROFILE-LEGIBILITY` version 1 (candidate, MEDUI-DEC-016, rule L01:
  4.5:1 over logical theme colours). TrustSC does not claim it: `medui-conformance.toml` claims
  RENDERED and EVIDENCE, and `text-contrast` maps to no shared rule (ADR-026 section 3). Whether the
  local check agrees with L01 on every pair was not assessed. #242 tracks the contract release;
  claiming the profile is the maintainer's decision.

### MduX#425: header lines and `layout: Horizontal`

MedUI `0872dfa` (MEDUI-DEC-014) settles both halves: a screen may declare `Vertical` or
`Horizontal`, the `layout:` block has exactly `spacing` and `padding`, a missing one is
`MEDUI-E012`, another entry `MEDUI-E013`, and anything written twice `MEDUI-E010`. TrustSC does what
the contract says in each probe: `layout-horizontal` is accepted, `layout-no-padding` gives
`MEDUI-E012` at 2:5, `layout-unknown-entry` `MEDUI-E013` at 2:52, `layout-repeated` and
`surface-repeated` `MEDUI-E010` at 3:5 and 4:5 (`expected.json`, section `medui`). MduX refuses the
first and accepts the other four. The record still lists the four refusals under
[#222](https://github.com/Compliatory/TrustSC/issues/222) ("refusals only TrustSC makes"), written
when the contract was silent; since DEC-014 they are contract rules and the open difference is MduX
being behind its own pin ([#257](https://github.com/Compliatory/TrustSC/issues/257)). Repointing
those `issues` entries is a record change for the next PR that touches `expected.json`. ADR-032: fixed in MduX.

### MduX#426: identifiers

The contract (unchanged at `0872dfa`) says identifiers contain ASCII letters, digits, `_` or `-`.
TrustSC refuses `a.b` (`MEDUI-E033` at 5:13, probe `identifier-dot`) and accepts `1a`
(`identifier-digit-first`), which the contract does not forbid; MduX does the opposite on both. The
record names [#221](https://github.com/Compliatory/TrustSC/issues/221) (and #227 for the dot). If a
leading digit is to be forbidden, that is a MedUI change, as MduX#426 itself says. ADR-032: fixed in MduX.

### MduX#427: internal errors and `MEDUI-E002`

TrustSC has no `MEDUI-E000` internal-error path for these sources: `status-count-mismatch` gives
`TRUSTSC-X004` at 4:5 (the `compiled` section records MduX's `MEDUI-E000` for the same source),
`requirement-empty` and `source-empty` give `MEDUI-E033` at 10:22 and 10:17, where `mdux-medui-check`
accepts them. The record holds only the `mdux-medui-check` side of the last two; the internal error
that `mdux-meduic` gives on them is the issue's reproduction and was not rerun here. Two TrustSC
codes are not the contract's: MedUI `0872dfa` registers `MEDUI-E036` (state and colour counts) and
`MEDUI-E055` (image size) in MEDUI-DEC-015, so the question MduX#427 leaves to MedUI ("the right
code has to be settled") is already answered, and MduX's `MEDUI-E002` is wrong by it. TrustSC
reports `TRUSTSC-X004` and `TRUSTSC-X003` until [#239](https://github.com/Compliatory/TrustSC/issues/239)
emits the registered codes (`docs/dsl/conformance.md`); the probes `status-count-mismatch` and
`image-size-mismatch` are recorded under #222 and #221 and flip when it does.

### MduX#420 and #422: ink containment

MduX#420 describes texels near 3/255 that vanish after blending, so that the rendered ink is one
pixel narrower than the compiler's budget. TrustSC shares the measurement but not the failure. Its
ink threshold is `INK_DELTA` = 8 steps per channel (`crates/trustsc-ui-verify/src/checks.rs`), so
a 3/255 texel is not ink here either, and the body of PR #161 recorded that faint edge texels up to
about 10/255 are not counted, at most one pixel per side. The checks do not turn that into a
failure: `ink-containment` version 2 only looks for ink spilling outside the node, and
`glyph-area-coverage` version 3 accepts an ink count between the baked run's visible and painted
counts. This was not exercised on MduX's `notice-panel` ru-RU case; no probe observes it, and the
TrustSC text of ADR-026 does not state the faint-texel behaviour. Which side owns a tolerance is
MduX's decision.

MduX#422 is a real inconsistency in MduX `v0.9.0`: its ADR-016 and `canonicalRenderedCheckFor()` say
`InkContainment` does not map to R02, while `tools/verify/MeduiEvidence.cpp` does map it, and 16 of
the 32 rows of the committed `expected/mdux-rows.json` are `ink-containment` rows. TrustSC maps
nothing to R02 (ADR-026 section 3: its predicate takes node bounds, sees an 8 pixel ring and is
stronger than the rule), which is MduX's ADR-016 position and is why the `evidence` probes show TrustSC
with no rows ([#226](https://github.com/Compliatory/TrustSC/issues/226)). MedUI `0872dfa` also says,
in `spec/profiles.md`, that a row under a shared identity carries exactly the outcome of the shared
rule and never that of a stronger local predicate; a consumer evaluates the shared rule separately
or reports no row. That excludes the third option of MduX#422 and leaves MduX to choose between the
first two. Whether TrustSC should evaluate R02 separately and report it beside its own check is a
maintainer decision; until then the evidence of the two sides stays not comparable on this check.

### MduX#401: vi-VN and ru-RU drafts

TrustSC has the same limit and says so: its vi-VN and ru-RU strings are unreviewed placeholders
(`docs/verification/locale-review/`), and a reader's review is
[#184](https://github.com/Compliatory/TrustSC/issues/184). No probe compares the two projects'
strings, so whether they agree is not known. MduX#401 is shown as closed on GitHub although the
changelog says the issue is "still open" for the font work; the draft status rests on the changelog
and the recipes.

### Layout containers

The 0.9.0 changelog calls `Column`, `Grid` and `Overlay` local extensions (draft `A2-DRAFT-A6`),
which was right for the MedUI it pins (`401bdcb`). MedUI `0872dfa` defines them (MEDUI-DEC-011) and
TrustSC removed the labels when it moved its pin ([#237](https://github.com/Compliatory/TrustSC/issues/237)).
They agree where probed: `layout / container_layout` has the same eight node ids, order and
rectangles, and the corpus sources for container depth, positions, empty containers and container
goldens give the same verdict and codes on both sides. The differences are `container-spacing-fill`
(MduX `MEDUI-E051`, TrustSC `MEDUI-E033`, [#257](https://github.com/Compliatory/TrustSC/issues/257)),
the order of compiled container backgrounds ([#231](https://github.com/Compliatory/TrustSC/issues/231))
and TrustSC's own code `TRUSTSC-X008` for a covered node, which MedUI registers as `MEDUI-E072`
([#240](https://github.com/Compliatory/TrustSC/issues/240)). MduX relabelling them is its own re-pin.

## Not covered

- Runtime behaviour in a window: no pointer or key input was injected into either project's window
  or app loop, so MduX's hit testing, activation on release, occlusion and key handling are not
  observed (only the pixel its scenario compiler resolves), nor is TrustSC's repeat policy or
  edge deletion against MduX (TrustSC's keyboard rules are checked against the shared profile
  vectors instead); touch. Keyboard operation at MduX `develop` is described above, not
  run.
- Rendered pixels that depend on a rasteriser or a driver: glyphs, edges, a bound widget's content,
  the frames of locales other than en-US, and any GPU other than lavapipe.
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

## The CI job

[`.github/workflows/interop.yml`](../../.github/workflows/interop.yml) runs
[`scripts/interop/run.py`](../../scripts/interop/run.py) on every pull request and on `main`
(step 2). It builds, in the pinned `gcc:16.1.0` image with the pinned CMake, only the MduX tools and
TrustSC tools the script calls, from clean checkouts of public repositories; it needs no secret and
no Vulkan device. MduX is built afresh each time: a restored build directory would be rebuilt anyway,
since a checkout gives every source a new time. TrustSC's `ci.yml` is unchanged.

| Exit | Meaning | Messages |
|---|---|---|
| 0 | every probe ran and equals the record | |
| 1 | a difference in either direction, or an unclassified divergence | `NEW DIVERGENCE`, `CLOSED DIVERGENCE`, `CHANGED RESULT`, `UNRECORDED PROBE`, `PROBE DID NOT RUN`, with the section, the probe and its issues |
| 2 | no comparison could be made | `CANNOT COMPARE`: wrong or modified checkout, build failure, missing, crashing or silent tool, no JSON, no output file |

[`test_interop.py`](../../scripts/interop/test_interop.py) tests the comparison and these guards with
stand-in tools; the job runs it first.

**The record.** `expected.json` holds, per probe, the observed `result` and `issues`, the TrustSC
issues that track its divergence (`[]`: the two projects agree there). A divergence that is MduX's
to fix points at the epic #227 and names its [draft](upstream-drafts.md) in `note`. Where the result
itself shows agreement or divergence (verdicts, exit statuses, rectangles, table differences, theme
values) the two are checked against each other; elsewhere the classification is a reviewed
statement. It records messages and package digests of both sides, so a rewording is also a change.
Rendering, input and evidence differences are in the `rendered`, `input` and `evidence` sections
(#224, #225, #226; see "Rendering, evidence and input in the record"), the first and last only
with `--render`.

**The tool version is not compared.** A release of either project changes the version a tool
writes into its `report.json` (MduX `"toolVersion"`, TrustSC `toolchain_id = "<tool>-<version>"`,
which also sits in the screen and image recipes) and nothing else. `run.py` records the digest of a
`report.json` with that version replaced by `<tool-version>`, and with the digest of a recipe that
names the version replaced by the digest of the same recipe without it. The tool name and every other
byte still count, and only `report.json` files are treated so; a version in any other file is still a
difference. The recipes `run.py` writes for TrustSC take their toolchain id from the tool crate's
version. A pin bump that only changes a version number therefore leaves the job green (#250).

**After a change that closes, adds or alters a divergence**, run the script with `--update` in the
same pull request. A result that did not change keeps its `issues`; a new or changed one that is not
visibly an agreement gets `null`, which fails until someone writes the issue numbers or `[]`.

**Updating the pins.**

1. Put the new MduX or MedUI commit in [`pins.toml`](../../scripts/interop/pins.toml). The MedUI
   commit must equal the one of `medui-conformance.toml` (tested). MduX's own MedUI pin may differ
   and is documented as `own_medui_commit` (checked against the MduX checkout by `run.py`); update it
   when the MduX commit changes.
2. For the compiler image (with its digest), CMake (with the SHA-256 of Kitware's published
   manifest) or Rust, change `pins.toml` and `interop.yml` together (tested), and the entry in the
   [SOUP register](../governance/soup-register.toml).
3. Build both pinned checkouts as in "How it was run" and run
   `run.py ... --update`; classify every `null`; update this audit and the issues.
4. Commit pins and record together. The job's output on the pull request is the check that the
   record also holds in the pinned image.

**Weekly report.** On Mondays, and on a manual run with `heads` set, the job takes the MduX
`develop` and MedUI `main` heads (`--any-commit`) with the same toolchain. It blocks nothing: the
differences are in the job summary, and a head that needs another toolchain just fails there.

Step 3's [common reference screen](reference-screen/README.md) is the `reference` section of the
record: the job bakes it with the MduX tools and compares rectangles, golden references and node
order. It found one divergence this audit missed, the compiled node order
([#231](https://github.com/Compliatory/TrustSC/issues/231)).

**Rendering in the job.** The job installs `mesa-vulkan-drivers` (lavapipe), builds the two extra
MduX tools (`mdux-verify-bake`, `mdux-verify-ui`) and TrustSC's `reference_screen`, and passes
`--render`. A run without that flag (a machine with no Vulkan device) compares the other sections
and prints which it skipped; `--update` refuses to run without it, so the record always holds the
rendered sections.

Not covered by the job: the text and edge pixels of a frame, other drivers, keys against MduX
`develop`, and any hit test of MduX.
