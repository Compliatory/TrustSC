# MduX and TrustSC evidence outcomes on an equivalent screen

Comparison of 2026-12-04 for [#183](https://github.com/Compliatory/TrustSC/issues/183), the TrustSC
side of [MduX#421](https://github.com/ambroise-leclerc/MduX/issues/421) item 4. It records one run
of each project. It is not a conformance claim, and nothing in CI repeats it.

**Result: only one of the two envelopes exists.** MduX derives a shared evidence envelope for its
screen; TrustSC derives none for the equivalent, because none of its checks on that screen maps to
a shared rule. The comparison below is therefore between the projects' check results, not between
envelope rows, and #183 stays open.

**Note on a common screen ([#227](https://github.com/Compliatory/TrustSC/issues/227)).** One source
both projects compile now exists: [reference-screen](reference-screen/README.md). It still yields no
comparable row.

**Note of 2026-12-05 ([#188](https://github.com/Compliatory/TrustSC/issues/188)).** TrustSC now
refuses `@safety_critical` on a `Label` with `MEDUI-E070`, as MduX does, so the annotated variant
below no longer compiles. The 4 rows it derived are a record of the commit named there, not of
current behaviour. No TrustSC screen can currently yield a shared envelope row. The recorded results
below are unchanged and were not re-run.

**Note of 2026-12-05 ([#189](https://github.com/Compliatory/TrustSC/issues/189)).**
`golden_bounds` is now `trustsc.local/ink-in-bounds` version 2 ([ADR-026](../adr/ADR-026-locally-versioned-observation-profiles.md)).
A later lavapipe run of `examples/endoscope_monitor` alone passes it on `emergency-halt` in all four
locales (en-US measured ink `{x:750, y:29, width:83, height:13}`). The run still fails on
`text_presence` and `text_contrast` (#190, #191). The recorded results below are version 1 results;
MduX was not re-run. With [#190](https://github.com/Compliatory/TrustSC/issues/190),
`text_presence` is `trustsc.local/glyph-area-coverage` version 3, and a later lavapipe run of the
example passes it on `screen-title`, `freeze` and `emergency-halt` in all four locales; only
`text_contrast` still fails, on `freeze` and `emergency-halt` (#191). Version 3 compares the amount
of ink, not its shape; MduX's localized text presence check compares coverage pixel by pixel, so the
two passes are not equivalent.

With [#191](https://github.com/Compliatory/TrustSC/issues/191), the labels of the light button faces,
`Fault` and `Neutral` among them, are drawn dark instead of near-white. The check and its 4.5:1
minimum are unchanged. The example now passes `--verify-ui` in all four locales, and its screen
package and verification file are committed and checked in CI. MduX was not re-run, and the screen
pair is still not the agreed one (item 2 below).

## What was run

| | MduX | TrustSC |
|---|---|---|
| Commit | `83eab2d9e6e5626419f651c582b08140284b519b` (head of `develop`) | `3a919546a58ac259cdf34db2cb9ec64e3f574028` |
| Screen | `recipes/screen/endoscope-monitor` | `examples/endoscope_monitor` |
| Build | clone of that commit; CMake 4.2.3, Ninja 1.13.2, GCC 16.1.0, Release, examples and tests off | `cargo build --locked` |
| Renderer | lavapipe, `llvmpipe (LLVM 21.1.8, 256 bits)` | the same |
| Contract pin | `9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb` | the same |
| Locales | en-US, fr-FR, ru-RU, vi-VN | the same |

```sh
# MduX, from a build directory of a clone
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json tools/mdux-verify-ui \
    --screen=<clone>/generated/screen/endoscope-monitor --locales=all --medui-evidence-out=<dir>
# TrustSC (exits 1, see the results)
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json cargo run --locked -p endoscope_monitor -- \
    --verify-ui=<dir> --locales=all --medui-evidence-out=<dir>/evidence
```

## How equivalent the screens are

Same surface (1280x720), layout, node ids and order, theme token names, safety annotations on
`emergency-halt` and `insufflation-pressure`, positioned `ecg-lead-ii`, requirement ids of the
three traced nodes. Not the same, all for lack of an equivalent in what TrustSC embeds (an
application cannot supply its own packages):

| Item | MduX | TrustSC |
|---|---|---|
| Font | DejaVu | Roboto 16 px |
| Strings (title, freeze, halt) | "Endoscope Monitor", "FREEZE", "HALT" | `STR-NS-PATIENT-ID`, `STR-NS-ACK`, `STR-HELLO-WORLD` |
| Classifier states | `STR-EM-CLASS-0..3` | `STR-NS-NOMINAL`, `-ALERT`, `-FAULT`, `-ACK` |
| `brand-mark` | `brand-mark`, 240x72 | `LOGO-ACME`, 144x48 (images are not scaled) |
| `screen-title` rectangle | 242x72 at x=240 | 338x72 at x=144, so the later nodes keep their rectangles |
| Pressure template | `TPL-PRESSURE-MMHG` | `TPL-SEDATION-INDEX` |
| `patient-id` charset | `PATIENT-ID` | default `AsciiText` |

The screen has not been agreed with MduX; the wording and rectangle differences above change what
is drawn, so a pixel-level comparison would mean nothing.

## What each frame shows

| Content | MduX verification frame | TrustSC verification frame | Class |
|---|---|---|---|
| Theme values | light top bar | dark top bar | intentional (each product's theme) |
| Buttons | faded face, label in the token colour, top left | solid face, near-white label, centred | intentional rendering; its contrast result is defect [#191](https://github.com/Compliatory/TrustSC/issues/191) |
| `insufflation-pressure`, `ecg-lead-ii` | rectangle filled with the token colour | a reading "0" and a flat trace | intentional (different verification inputs) |
| `wall-clock`, `classifier-state`, `patient-id`, `endoscope-view` | nothing drawn | pinned clock, first state, empty field, synthetic surface | intentional (different verification inputs) |

So MduX's passes on `insufflation-pressure` judge a filled rectangle, TrustSC's judge a drawn
reading.

## Outcomes, check by check

MduX: 44 obligations, 11 per locale, all `Held`; envelope of 32 rows, all `pass`, 12 outcomes left
out as local (`LocalizedTextPresence`). TrustSC: 120 obligations (29 results and one unmeasured per
locale), reconciliation without problems, run **failed**; no envelope
("no obligation of this screen maps to a shared rule").

"All" means the four locales. "-" means the project does not owe that check there.

| Node | Subject | MduX | TrustSC | Difference and class |
|---|---|---|---|---|
| `emergency-halt` | extent | `Bounds` (`extent-equality`, shared) pass, all | `extent_equality` pass, all | same outcome; TrustSC does not map it: intentional ([ADR-026](../adr/ADR-026-locally-versioned-observation-profiles.md) §7.2, proposed: it cannot see overflow) |
| `emergency-halt` | tint | `ColorHash` (`tint-composition`, shared) pass, all | - | intentional: TrustSC's button paints two colours, and its tint check runs on `Label` only. `chrome_color` (local) passes, all |
| `emergency-halt` | ink stays inside | `InkContainment` (`ink-containment`, shared) pass, all | `ink_containment` pass, all | same outcome; different arithmetic, unmapped in TrustSC: intentional (ADR-026 §3) |
| `emergency-halt` | golden rectangle, ink search | - | `golden_bounds` **fail**, all | defect [#189](https://github.com/Compliatory/TrustSC/issues/189): the ink counted is the neighbours' |
| `emergency-halt` | pixel digest | - | `color_hash` `no_baseline`, all | intentional (backend baseline, none committed) |
| `emergency-halt` | text drawn | `LocalizedTextPresence` pass, all | `text_presence` **fail**, all | defect [#190](https://github.com/Compliatory/TrustSC/issues/190) |
| `emergency-halt` | contrast | - | `text_contrast` **fail**, all (2.59 to 2.66) | defect [#191](https://github.com/Compliatory/TrustSC/issues/191); MduX has no such check |
| `freeze` | ink stays inside | `InkContainment` pass, all | `ink_containment` pass, all | as above |
| `freeze` | text drawn | pass, all | `text_presence` **fail**, all | defect #190 |
| `freeze` | contrast | - | `text_contrast` **fail**, all (2.30) | defect #191 |
| `screen-title` | ink stays inside | `InkContainment` pass, all | `ink_containment` pass, all | as above |
| `screen-title` | text drawn | pass, all | `text_presence` **fail** en-US, fr-FR, ru-RU; pass vi-VN | defect #190 (the rectangle differs from MduX's) |
| `screen-title` | contrast | - | `text_contrast` pass, all | intentional (TrustSC only) |
| `insufflation-pressure` | extent | `Bounds` (`extent-equality`) pass, all | - (`golden_bounds` pass, all) | intentional (ADR-026 §7: no extent equality on dynamic content) |
| `insufflation-pressure` | tint | `ColorHash` (`tint-composition`) pass, all | - (`color_hash` `no_baseline`, all) | intentional (no tint check on dynamic content) |
| `insufflation-pressure` | ink, contrast | - | `ink_containment`, `text_contrast` pass, all | intentional: MduX owes text checks on static text only |
| `ecg-lead-ii` | extent | `Bounds` (`extent-equality`) pass, all | - (`golden_bounds`, `ink_containment` pass, all) | intentional, as for the reading |
| `wall-clock`, `classifier-state` | ink, contrast | - | pass, all | intentional (TrustSC checks every drawn node) |
| `patient-id` | chrome, ink, contrast | - | `chrome_color`, `ink_containment` pass; contrast unmeasured (empty field) | intentional |
| `topbar-background`, `freeze` | fill colour | - | `chrome_color` pass, all | intentional (TrustSC only) |
| `brand-mark`, `endoscope-view` | ink stays inside | - | `ink_containment` pass, all | intentional (TrustSC only) |

## Why no envelope row can be shared today

TrustSC maps one check to a shared rule, `tint_composition`, which it owes only for a `Label` with a
`ColorHash` golden reference. Adding `@safety_critical(cv_check: [ColorHash])` to `screen-title` on
both sides was tried:

- TrustSC (the commit above plus that one uncommitted line) derives 4 rows, `screen-title`,
  `tint-composition`, all `pass`.
- MduX refuses the source with `MEDUI-E070`: a `Label` takes no `requirement`, which the annotation
  makes mandatory.

TrustSC accepting it is defect [#188](https://github.com/Compliatory/TrustSC/issues/188). So the two
projects currently have no obligation (node and shared check) that both can express.

## Identity fields

Compared between a MduX row and a row of the annotated TrustSC variant. The pinned profile says
evidence rows are scoped to their producer and are not paired across consumers
(`spec/profiles.md`), so these differences prevent pairing by design.

| Field | MduX | TrustSC | Class |
|---|---|---|---|
| `contract`, `profile`, `locale`, `scenario` (`static`), `frame` (0), `node` | equal | equal | agree |
| `producer` | `mdux-verify-ui`, commit | `trustsc-ui-verify`, commit | intentional |
| `artifact` | compiled package digest | compiled package digest, other encoding | intentional |
| `assets` | `font/<locale>`, `text/<locale>`, `goldens/<screen>`, `image/…`, `shader/mdux-ui` | every embedded font, image and SPIR-V module | intentional (the producer declares the ids) |
| `screen` | `endoscope-monitor` (artifact id) | `EndoscopeMonitor` (source name) | intentional per producer; a future paired comparison must map it |
| `capture` | `endoscope-monitor.<locale>` | `base` | intentional |
| `backend` | `llvmpipe (LLVM 21.1.8, 256 bits)` | `lavapipe` | intentional (no aliasing, by the profile) |
| `configuration` | digest | digest | intentional |

## What is missing for #183

1. An envelope from TrustSC for the equivalent screen. It needs a shared obligation both projects
   can express: more TrustSC mappings (`extent-equality` and `ink-containment` need new local
   versions, ADR-026), once #188 is decided.
2. A screen agreed with MduX#421, with the same strings, image and fonts.
3. A TrustSC run that passes: done with #189, #190 and #191 (see the note of 2026-12-05).
   At the commit compared, `endoscope_monitor` had no committed
   screen package or verification file, and CI only builds it.
