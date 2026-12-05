# Native-reader review of the `vi-VN` and `ru-RU` strings

**No review has taken place.** The `vi-VN` and `ru-RU` wording is an unreviewed engineering
placeholder, not approved for clinical use (issue #184). This folder holds what a reviewer needs and
where the outcome is recorded:

- [Vietnamese sheet](vi-VN.md)
- [Russian sheet](ru-RU.md)

Each sheet lists every string of its locale: the on-screen strings of
`tools/trustsc-font-baker/fixtures/roboto-demo.toml` and the manual prose of
`examples/class_c_monitor/manual.toml`.

## Who reviews

A competent native reader of the language, one per sheet. Terms of anaesthesia and EEG monitoring
also need someone who knows them; say in the reviewer record which of the two you cover.

## Screenshots

Judge each on-screen string in context. A Vulkan driver is needed (a GPU, or Mesa's lavapipe). From
the repository root:

```bash
cargo run --locked -p hello_world -- --verify-ui=generated/verification --locales=vi-VN,ru-RU
cargo run --locked -p class_c_monitor -- --verify-ui=generated/verification --locales=vi-VN,ru-RU
cargo run --locked -p endoscope_monitor -- --verify-ui=generated/verification --locales=vi-VN,ru-RU
```

The pictures are `generated/verification/<item>/<locale>/screenshot.ppm` (start-up screen) and
`step-<scenario>-<label>.ppm` (NeuroSense 500 only), with `<item>` one of `hello-world-ui`,
`neurosense-ui` and `endoscope-monitor-ui`. The third command is expected to end in an error (#189,
#190, #191); it still writes its screenshots. PPM opens in most image viewers; ImageMagick converts
it (`magick screenshot.ppm screenshot.png`).

- Normal status: `step-adequate-anesthesia-adequate.ppm`. Fault status:
  `step-burst-suppression-alert-latched-after-episode.ppm`. No scenario shows the alert status.
- Without a build, the committed manual pictures under
  `generated/manual/class_c_monitor/<locale>/images/` show the NeuroSense 500 screens.

## Filling in an entry

| Field | Content |
|---|---|
| Verdict | `accept` or `reject` |
| Reviewed source | the `en-US source` text you judged it against, copied exactly |
| Reviewed text | the `Current` text you judged, copied exactly |
| Reviewed layout id | the `Layout id` of the entry (`none` for manual prose), copied exactly |
| Proposed correction | required with `reject` |
| Reviewer | your name |
| Date | `YYYY-MM-DD` |
| Comment | optional |

Leave an entry's review fields empty until you have judged it. Record the sheet through a commit or
a pull request, so that who recorded what stays in the history.

A correction must use only characters of the recipe's `[[charset]]`, be in Normalization Form C,
hold no combining mark, and fit the box and line breaking given in the entry.

## After the review

1. For each `reject`, change the string in the recipe or in `manual.toml`.
2. Re-bake the 16 px font package, then the `HelloWorld`, `NeuroSense500` and `ContainerLayout`
   screen packages ([build integration](../../dsl/build-integration.md)).
3. In the sheets, update the facts of every entry that `locale_review` reports (it prints the
   expected lines). Do this before pushing: CI runs that test before it generates the manual.
4. Re-bake the committed verification files (`--verify-ui=<dir> --locales=all --bake-verification`
   for `hello_world`, `class_c_monitor` and `container_layout`), and review the differences.
5. Update what else pins those bytes: `crates/trustsc-ui-dsl-authoring/tests/golden/*.rs.txt`, the
   font digest in the tests of `crates/trustsc-ui-dsl-authoring/src/canonical.rs` and
   `tools/trustsc-medui-check/tests/fixtures/neurosense.ir.json`. Then take the committed manual from
   the `user-manual-regenerated` artifact of CI. A changed entry is judged again; it is complete
   when its verdict is `accept`.
6. When every entry of a locale is `accept`, remove the unreviewed-placeholder warning that opens its
   manual introduction, and update the `Current` line of `manual:intro`. This voids that entry's
   `accept`: the reviewer judges the introduction again, as it will be published.
7. Only when every entry, that one included, is `accept` may the other statements that the locale is
   unreviewed be removed (the sheet's status line, this page, the recipe comment, the `manual.toml`
   comment, ADR-004, build integration, the usability engineering and risk management files), and
   the review be noted in `CHANGELOG.md` under a new entry.

If an en-US source, a translation or a `Layout id` changes later, an `accept` no longer covers the
entry: judge it again.

## What is checked automatically

`cargo test -p trustsc-medui-check --test locale_review` fails when a sheet and its sources differ:
a missing or extra string, a changed source or current text, a changed line breaking, screen box or
measured width. It also refuses an incomplete verdict, and an `accept` whose reviewed source,
text or layout id is no longer the current one. The layout id covers line breaking, box size and
measured width, not position, colour or neighbouring content. It cannot tell whether a review is genuine or right, and the hand-written
context and safety notes are not checked.
