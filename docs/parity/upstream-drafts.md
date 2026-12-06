# Drafts for MduX and MedUI

Drafted from the [interoperability audit](interoperability-audit.md). **None has been posted.** A
maintainer decides whether, where and in what form each is filed. Pins: MduX
`83eab2d9e6e5626419f651c582b08140284b519b`, MedUI `9a57f6462b6f8dbdf1f0b8b4519674f1c6235dbb`.
Probe names refer to [`scripts/interop/probes.py`](../../scripts/interop/probes.py).

Note, 2026-12-05: the interoperability pins have since moved to MduX `df47915` (then `v0.9.0`, `3c9405b`) and MedUI `401bdcb`.
The probe results are unchanged there; the drafts keep the commits they were written at.

## MduX

### X1. `layout: Horizontal` is refused

The language contract lets a screen declare one `Vertical` or `Horizontal` layout. Probe
`layout-horizontal` gets `MEDUI-E016` ("the bounded layout solver accepts Vertical screens") from
`mdux-medui-check` and `mdux-meduic`. TrustSC accepts it.

### X2. The layout line is checked loosely

`layout-repeated` (two `layout:` lines), `layout-unknown-entry` (`margin: 0px;`),
`layout-no-padding` and `surface-repeated` are all accepted by `mdux-medui-check`. Expected: a
diagnostic, or a contract statement of what is ignored.

### X3. An identifier may contain `.`

`identifier-dot` (`id: a.b;`) is accepted. The contract limits identifiers to ASCII letters, digits,
`_` and `-`.

### X4. Mismatched `states` and `colors` counts end in an internal error

Probe `status-count-mismatch`, compiled with a recipe: `MEDUI-E000` "the compiler stopped on an
internal error: ... per-state colours do not pair one-to-one with the states". `mdux-medui-check`
accepts the source.

### X5. Button labels are hard to read, and no check says so

On the committed endoscope monitor (lavapipe, en-US) the `freeze` label measures 1.46:1 and the
`emergency-halt` label 2.31:1 against the face: both are drawn in the face tint over the same tint
at reduced coverage. `mdux-verify-ui` passes all obligations; it has no contrast check. This is a
usability question for a safety-critical control. TrustSC pairs each face with a label colour and
checks 4.5:1 (provisional value).

### X6. Buttons cannot be operated by keyboard

From reading `resolvePress()`, `ADR-018`, `ADR-019` and the monitor example: no path activates a
button from a key. TrustSC added focus traversal and Enter activation because some target devices
have a keyboard and others do not. Question: should MduX do the same, with the same rules (Enter
down arms, Enter up activates, a held key acts once, no initial focus, Space does not activate)?

### X7. Identical source, different code

`image-size-mismatch` reports `MEDUI-E002`, whose meaning in the diagnostic contract is "recipe
member missing".

## MedUI

Each item asks for a rule and conformance cases, so that both implementations can follow it.

| Id | Subject | Today | Proposal |
|---|---|---|---|
| U1 | Repeated field | MduX accepts, TrustSC `E010` | refuse at the repetition (`MEDUI-CASE-SYNTAX-DUPLICATE-FIELD`) |
| U2 | Empty screen and empty `Row` | MduX accepts, TrustSC `E012` | decide |
| U3 | Empty `requirement` or `source` string | MduX accepts, TrustSC `E033` | refuse; an empty requirement traces nothing |
| U4 | `@safety_critical` with no or empty `cv_check` | MduX accepts, TrustSC refuses | decide |
| U5 | `states` and `colors` counts | TrustSC `X004`, MduX internal error | a shared code |
| U6 | A later node covering a `CriticalButton` or a golden node | TrustSC `X008`, MduX compiles it | a shared refusal; an operator could press a control that is not the one seen |
| U7 | Image size differing from the baked image | TrustSC `X003`, MduX `E002` | a shared code |
| U8 | `layout:` and `surface:` order and multiplicity | MduX free, TrustSC fixed | state it |
| U9 | `Button` with `on_press`; `CriticalButton` with `source`; annotation on a `Row` | codes differ | cases that pin every reported code |
| U10 | Sizes of `0px` or above 65535, `max_length` bounds, leading digit in an identifier | verdicts or codes differ | state the ranges |
| U11 | Theme token values | 4 of 8 differ | fix the RGBA values in the contract, with the contrast they must give |
| U12 | Button presentation | face, label colour, placement and states differ | define them, or a minimum they must meet |
| U13 | Keyboard operation, key repeat, delete at an edge | differ | extend the interaction profile |
| U14 | Bake recipes, source asset formats, compiled packages, reports, scenarios | mutually unreadable | decide which are contract and publish schemas |
| U15 | Product character sets and numeric templates | MduX recipe tables, TrustSC built-ins | state how a product declares them |
| U16 | Extent equality and tint composition on buttons | MduX maps to R01/R03, TrustSC does not map extent equality | cases that decide applicability |
| U17 | A common reference screen with its resources | each project has its own | host it in MedUI (step 3): [proposal](reference-screen/README.md) |
| U18 | Compiled node order of container backgrounds | MduX in place, TrustSC first | state it |

Existing upstream items that overlap: Compliatory/MedUI#31 (themes), #32 (containers), #33 (local
extensions in the manifest).
