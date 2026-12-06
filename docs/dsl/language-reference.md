# MedUI DSL language reference

The machine-readable form of the language (components, fields, closed sets, theme tokens,
diagnostics) is [`grammar.json`](grammar.json), generated from the compiler's tables. Every fenced
`medui` block in `docs/dsl/` is compiled by a test: a block that is not a whole screen is compiled
as the content of a 1920x1080 `Vertical` screen, and a block that must be refused is preceded by
`<!-- medui-expect: CODE -->`.

## Supported constructs in the first slice

```medui
Screen HelloWorld {
    layout: Vertical { spacing: 16px; padding: 24px; }

    @safety_critical(cv_check: [Bounds, ColorHash])
    CriticalButton {
        id: hello-world-label;
        requirement: "REQ-HELLO-001";
        width: Fill;
        height: 80px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        on_press: NoOp;
    }

    VulkanViewport {
        id: hello-world-viewport;
        width: Fill;
        height: 280px;
        stream_source: "HELLO_WORLD_SIM";
    }
}
```

## Monitor widgets and the `Row` container

```medui
Screen NeuroSense500 {
    layout: Vertical { spacing: 8px; padding: 16px; }

    Row {
        id: topbar;
        height: 48px;
        spacing: 16px;
        Label {
            id: device-title;
            width: 340px;
            height: 48px;
            text: t("STR-NS-TITLE");
            color: Theme.Colors.Title;
        }
        Clock {
            id: wall-clock;
            width: Fill;
            height: 48px;
            format: DateTimeSeconds;
        }
        StatusIndicator {
            id: system-status;
            width: 200px;
            height: 48px;
            requirement: "REQ-NS-003";
            source: "MONITOR_STATUS";
            states: [t("STR-NS-NOMINAL"), t("STR-NS-ALERT"), t("STR-NS-FAULT")];
        }
    }

    @safety_critical(cv_check: [Bounds, ColorHash])
    NumericDisplay {
        id: sedation-index;
        width: Fill;
        height: 120px;
        requirement: "REQ-NS-001";
        template: "TPL-SEDATION-INDEX";
        source: "SEDATION_INDEX";
        color: Theme.Colors.ScoreDigits;
    }

    VulkanViewport {
        id: eeg-dsa;
        width: Fill;
        height: Fill;
        stream_source: "EEG_DSA";
    }
}
```

## Nested containers: `Column`, `Grid`, `Overlay`

`Column`, `Grid` and `Overlay` are defined by the contract since MedUI 0.4.0 (MEDUI-DEC-011) and
solved by TrustSC as ADR-029 describes
([ADR-029](../adr/ADR-029-nested-containers-column-grid-overlay.md)), resolved entirely at build
time. The committed screen
[`container_layout.medui`](../../examples/container_layout/container_layout.medui) uses all three;
this is its shape, shortened:

```medui
Screen ContainerLayout {
    layout: Vertical { spacing: 8px; padding: 8px; }
    surface: 528px, 400px;

    Column {
        id: panel;
        width: Fill;
        height: Fill;
        spacing: 8px;
        align: Center;
        Grid {
            id: tiles;
            width: Fill;
            height: 168px;
            columns: 2;
            align: Center;
            Image {
                id: tile-a;
                width: 144px;
                height: 48px;
                source: img("LOGO-ACME");
            }
        }
        Overlay {
            id: badge;
            width: 300px;
            height: 100px;
            align: End;
            valign: Bottom;
            Image {
                id: badge-back;
                width: 144px;
                height: 48px;
                source: img("LOGO-ACME");
            }
        }
    }
}
```

Nesting:

- containers hold leaves and containers, at most four enclosing each other (`Row` included, the
  screen's `layout:` not counted); a `Row` cannot be inside a `Row` at any distance
- containers need a `Vertical` screen; a `Row` below another container has no `width` and takes the
  width its parent offers
- only different children of an `Overlay` (and what they contain) may overlap; a background may lie
  under the nodes drawn after it

Alignment, with integer arithmetic that leaves any remainder unused:

| Field | Container | Values (default first) |
|---|---|---|
| `align` | `Column`, `Grid`, `Overlay` | `Start`, `Center`, `End` |
| `distribute` | `Column` | `Start`, `Center`, `End`, `SpaceBetween` |
| `valign` | `Overlay` | `Top`, `Center`, `Bottom` |

A child's `width: Fill` or `height: Fill` takes what its container offers: a share of the free
length along a `Column` or `Row`, the whole cell of a `Grid`, the whole box of an `Overlay`. A child
that does not fit is `MEDUI-E051`.

## `SignalTrace` (ADR-018)

```medui
    SignalTrace {
        id: eeg-trace;
        width: Fill;
        height: 240px;
        stream_source: "EEG_TRACE";
        color: Theme.Colors.Nominal;
    }
```

## Interactive widgets (ADR-015)

```medui
    Button {
        id: ack-button;
        width: 240px;
        height: 64px;
        position: 1392px, 720px;
        label: t("STR-NS-ACK");
        color: Theme.Colors.PrimaryAction;
        source: "ACK_BUTTON";
        requirement: "REQ-NS-004";
    }

    TextInput {
        id: patient-id-input;
        width: 512px;
        height: 48px;
        position: 1392px, 640px;
        source: "PATIENT_ID";
        max_length: 16;
        charset: AsciiText;
        color: Theme.Colors.Title;
        requirement: "REQ-NS-005";
    }
```

## A refused example

A literal string where a text key is required:

<!-- medui-expect: MEDUI-E017 -->
```medui
Label {
    id: title;
    width: 200px;
    height: 20px;
    text: "Heart rate";
    color: Theme.Colors.Title;
}
```

## Rules

- ids use ASCII alphanumeric characters, `_`, or `-`
- nothing is ignored: every field, the `surface:` pin and each `layout:` entry end with exactly one
  `;`; a field is written once per component or container; the layout block holds `spacing` and `padding` once each, and one `;` may follow its `}`; an
  annotation is `@safety_critical(cv_check: [...])` and nothing else on its line; a list has no
  empty element, though one `,` may follow its last; the screen's closing `}` is required
- sizes use `Npx` or `Fill`
- text uses `t("key")`
- safety annotations apply to the next component block only
- `CriticalButton` requires `requirement`, `label`, `color`, and `on_press`
- `VulkanViewport` requires `stream_source`
- `SignalTrace` requires `stream_source` and `color` (ADR-018)
- `Row` requires `id` and `height` (`Vertical` screens only) and is resolved away at compile
  time — the emitted package stays flat. `Row`, `Column`, `Grid` and
  `Overlay` nest up to four deep; their fields and geometry are in
  [ADR-029](../adr/ADR-029-nested-containers-column-grid-overlay.md)
- `Label` requires `text` and `color`; `Clock` requires `format`
- `NumericDisplay` requires `requirement`, `template`, `source`, and `color`
- `StatusIndicator` requires `requirement`, `source`, and `states`; `colors` is optional
- `Image` requires `source: img("IMAGE-ID")` and dimensions equal to the baked image's
  intrinsic size (no scaling)
- `Button` requires `label`, `color`, and `source` (a quoted event key); `requirement` is
  optional; declaring `on_press` is a compile error — framework-governed system events belong
  to `CriticalButton` (ADR-015)
- `TextInput` requires `source`, `max_length` (a positive character count), and `color`;
  `charset` is optional (defaults to `AsciiText`, the printable-ASCII baked glyph set) and
  `requirement` is optional; the compiler enforces
  `max_length × widest-glyph-advance ≤ width` against the declared charset
- any leaf component may declare `position: <X>px, <Y>px` — absolute screen coordinates, out of
  flow, fixed sizes only; the compiler enforces containment, no-overlap (except between different
  children of an `Overlay`), text budgets in the
  pinned box, and emits an automatic `Bounds` golden reference (ADR-014)
- a screen may pin its surface with `surface: <W>px, <H>px;` after the `layout:` line — a
  build configured for another surface fails the compile
- `Row` accepts `background: <token>;`, emitting a synthetic full-width `Panel` underlay,
  listed before every other compiled node when the row is at top level; any other container's
  background is listed just before its descendants
- `color` is the text color of a `Label` and a `NumericDisplay`, the face color of a `Button` or
  `CriticalButton` (whose caption stays light), and the caret color of a `TextInput`; without
  `colors`, every `StatusIndicator` state is drawn in the neutral token
- every color token (`color`, `colors`, `background`) must exist in the governed
  `THEME_COLORS` table — unknown tokens fail the compile
- `0px` is legal for layout `spacing`/`padding` and `position` coordinates, never for component
  sizes
- lists use `[a, b, c]`; one property per line

## Forbidden in the first slice

- loops
- conditionals
- recursion
- runtime scripts
- layout containers nested more than four deep, or a `Row` inside a `Row`
- hardcoded product strings
