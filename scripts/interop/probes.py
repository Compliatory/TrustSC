"""Small .medui sources, each isolating one construct, fed to both checkers by run.py.

Text keys, image ids and templates are ones TrustSC's built-in packages approve, because
trustsc-medui-check always resolves them and mdux-medui-check (without a recipe) never does.
A probe therefore isolates the language, not the resources.
"""

LAYOUT = "layout: Vertical { spacing: 0px; padding: 0px; }"
SURFACE = "surface: 800px, 600px;"


def label(ident="a", *extra, width="200px", height="40px"):
    fields = [f"id: {ident};", f"width: {width};", f"height: {height};",
              'text: t("STR-HELLO-WORLD");', "color: Theme.Colors.Title;", *extra]
    return block("Label", fields)


def block(kind, fields, annotation=None):
    head = [annotation] if annotation else []
    return "\n".join(head + [f"{kind} {{"] + [f"    {f}" for f in fields] + ["}"])


def screen(*items, header=(LAYOUT, SURFACE), name="Probe"):
    body = "\n".join([*header, *items])
    return f"Screen {name} {{\n" + "\n".join(f"    {l}" for l in body.split("\n")) + "\n}\n"


def button(kind="Button", ident="b", *extra, annotation=None, requirement=None, action=None):
    fields = [f"id: {ident};", "width: 200px;", "height: 60px;", 'label: t("STR-NS-ACK");',
              "color: Theme.Colors.Neutral;"]
    if requirement is not None:
        fields.append(f'requirement: "{requirement}";')
    if action:
        fields.append(action)
    fields += list(extra)
    return block(kind, fields, annotation)


def text_input(*extra, max_length="12"):
    return block("TextInput", ["id: f;", "width: 400px;", "height: 40px;", 'source: "S";',
                               f"max_length: {max_length};", "color: Theme.Colors.Title;", *extra])


def container(kind, ident, children, *fields):
    inner = "\n".join([f"id: {ident};", *fields, *children])
    return f"{kind} {{\n" + "\n".join(f"    {l}" for l in inner.split("\n")) + "\n}"


def sized(kind, ident, children, *fields):
    return container(kind, ident, children, "width: Fill;", "height: 200px;", *fields)


def status(states, colors):
    return block("StatusIndicator", ["id: s;", "width: 300px;", "height: 40px;", 'requirement: "R";',
                                     'source: "S";', f"states: [{states}];", f"colors: [{colors}];"])


HALT = "on_press: TriggerHalt;"
SC = "@safety_critical(cv_check: [Bounds, ColorHash])"

PROBES = {
    # file structure
    "minimal": screen(label()),
    "empty-screen": screen(),
    "no-layout": screen(label(), header=(SURFACE,)),
    "no-surface": screen(label(), header=(LAYOUT,)),
    "surface-before-layout": screen(label(), header=(SURFACE, LAYOUT)),
    "layout-after-node": screen(label(), LAYOUT, header=(SURFACE,)),
    "layout-horizontal": screen(label(), header=("layout: Horizontal { spacing: 0px; padding: 0px; }", SURFACE)),
    "layout-unknown-kind": screen(label(), header=("layout: Diagonal { spacing: 0px; padding: 0px; }", SURFACE)),
    "layout-no-padding": screen(label(), header=("layout: Vertical { spacing: 0px; }", SURFACE)),
    "layout-unknown-entry": screen(label(), header=("layout: Vertical { spacing: 0px; padding: 0px; margin: 0px; }", SURFACE)),
    "layout-repeated": screen(label(), header=(LAYOUT, LAYOUT, SURFACE)),
    "layout-trailing-semicolon": screen(label(), header=(LAYOUT + ";", SURFACE)),
    "surface-repeated": screen(label(), header=(LAYOUT, SURFACE, SURFACE)),
    "surface-zero": screen(label(), header=(LAYOUT, "surface: 0px, 600px;")),
    "two-screens": screen(label()) + screen(label(), name="Other"),
    "screen-name-hyphen": screen(label(), name="My-Screen"),
    # lexical
    "crlf": screen(label()).replace("\n", "\r\n"),
    "bom": "﻿" + screen(label()),
    "tabs": screen(label()).replace("    ", "\t"),
    "comment-own-line": screen("// a comment", label()),
    "comment-trailing": screen(label().replace("id: a;", "id: a; // why")),
    "two-fields-per-line": screen(label().replace("id: a;\n    width", "id: a; width")),
    "component-one-line": screen(" ".join(l.strip() for l in label().split("\n"))),
    "brace-on-next-line": screen(label().replace("Label {", "Label\n{")),
    "field-without-semicolon": screen(label().replace("width: 200px;", "width: 200px")),
    "field-double-semicolon": screen(label().replace("width: 200px;", "width: 200px;;")),
    "semicolon-after-block": screen(label() + ";"),
    "t-with-spaces": screen(label().replace('t("STR-HELLO-WORLD")', 't( "STR-HELLO-WORLD" )')),
    "string-escape": screen(button(action='source: "A\\"B";')),
    "identifier-non-ascii": screen(label("é1")),
    "identifier-digit-first": screen(label("1a")),
    "identifier-dot": screen(label("a.b")),
    "identifier-quoted": screen(label('"a"')),
    # values
    "width-zero": screen(label(width="0px")),
    "width-over-u16": screen(label(width="70000px")),
    "width-leading-zero": screen(label(width="0200px")),
    "width-no-unit": screen(label(width="200")),
    "field-repeated": screen(label("a", "width: 100px;")),
    "field-unknown": screen(label("a", "colour: Theme.Colors.Title;")),
    "requirement-empty": screen(button("CriticalButton", requirement="", action=HALT)),
    "source-empty": screen(button(action='source: "";')),
    "max-length-zero": screen(text_input(max_length="0")),
    "max-length-over-u16": screen(text_input(max_length="70000")),
    "charset-omitted": screen(text_input()),
    "charset-asciitext": screen(text_input("charset: AsciiText;")),
    "charset-product-name": screen(text_input("charset: PATIENT-ID;")),
    "charset-quoted": screen(text_input('charset: "AsciiText";')),
    "text-input-requirement": screen(text_input('requirement: "R";')),
    "button-requirement": screen(button(requirement="R", action='source: "X";')),
    "button-no-source": screen(button()),
    "button-on-press": screen(button(action="on_press: NoOp;")),
    "critical-no-requirement": screen(button("CriticalButton", action=HALT)),
    "critical-open-source": screen(button("CriticalButton", requirement="R", action='source: "X";')),
    "status-count-mismatch": screen(status('t("STR-NS-ALERT"), t("STR-NS-FAULT")', "Theme.Colors.Alert")),
    "status-empty-states": screen(status("", "")),
    "unknown-theme-token": screen(label().replace("Colors.Title", "Colors.Missing")),
    "hex-colour": screen(label().replace("Theme.Colors.Title", '"#FF0000"')),
    "clock-no-format": screen(block("Clock", ["id: c;", "width: 400px;", "height: 40px;"])),
    # safety
    "sc-label": screen(label().replace("Label {", f"{SC}\nLabel {{")),
    "sc-label-requirement": screen(f"{SC}\n" + label("a", 'requirement: "R";')),
    "sc-button-requirement": screen(button(requirement="R", annotation=SC, action='source: "X";')),
    "sc-critical": screen(button("CriticalButton", requirement="R", annotation=SC, action=HALT)),
    "sc-cv-empty": screen(button("CriticalButton", requirement="R", annotation="@safety_critical(cv_check: [])", action=HALT)),
    "sc-cv-repeated": screen(button("CriticalButton", requirement="R", annotation="@safety_critical(cv_check: [Bounds, Bounds])", action=HALT)),
    "sc-no-argument": screen(button("CriticalButton", requirement="R", annotation="@safety_critical", action=HALT)),
    "sc-same-line": screen(button("CriticalButton", requirement="R", action=HALT).replace("CriticalButton {", f"{SC} CriticalButton {{")),
    "sc-dangling": screen(label(), SC),
    "sc-twice": screen(button("CriticalButton", requirement="R", annotation=f"{SC}\n{SC}", action=HALT)),
    "sc-on-row": screen(f"{SC}\n" + container("Row", "r", [label()], "height: 100px;", 'requirement: "R";')),
    "sc-colorhash-clock": screen(f"{SC}\n" + block("Clock", ["id: c;", "width: 400px;", "height: 40px;", 'requirement: "R";', "format: TimeSeconds;"])),
    # containers and geometry
    "row": screen(container("Row", "r", [label()], "height: 100px;")),
    "row-empty": screen(container("Row", "r", [], "height: 100px;"), label()),
    "row-spacing-fill": screen(container("Row", "r", [label()], "height: 100px;", "spacing: Fill;")),
    "row-background": screen(container("Row", "r", [label()], "height: 100px;", "background: Theme.Colors.Neutral;")),
    "column": screen(sized("Column", "c", [label()])),
    "column-empty": screen(sized("Column", "c", []), label()),
    "grid": screen(sized("Grid", "g", [label("a", width="Fill", height="Fill")], "columns: 2;")),
    "grid-zero-columns": screen(sized("Grid", "g", [label()], "columns: 0;")),
    "overlay-overlap": screen(sized("Overlay", "o", [label("a"), label("b")])),
    "row-in-column-in-row": screen(container("Row", "r", [sized("Column", "c", [container("Row", "r2", [label()], "height: 50px;")])], "height: 300px;")),
    "container-depth-5": screen(sized("Column", "c1", [sized("Column", "c2", [sized("Column", "c3", [sized("Column", "c4", [sized("Column", "c5", [label()])])])])])),
    "container-position": screen(sized("Column", "c", [label()], "position: 0px, 0px;")),
    "positioned-overlap": screen(label("a", "position: 0px, 0px;"), label("b", "position: 10px, 10px;")),
    "positioned-over-flow": screen(label("a"), label("b", "position: 10px, 10px;")),
    "positioned-fill": screen(label("a", "position: 0px, 0px;", width="Fill")),
    "outside-surface": screen(label("a", "position: 790px, 0px;")),
    "overlay-covers-button": screen(sized("Overlay", "o", [button(action='source: "X";'), label()])),
    "overlay-covers-critical": screen(sized("Overlay", "o", [button("CriticalButton", requirement="R", action=HALT), label()])),
    "overlay-covers-golden": screen(sized("Overlay", "o", [f"{SC}\n" + button("CriticalButton", requirement="R", action=HALT), label()])),
    "image-size-mismatch": screen(block("Image", ["id: i;", "width: 100px;", "height: 100px;", 'source: img("LOGO-ACME");'])),
}
