#!/usr/bin/env python3
"""Feed each project's inputs to the other's tools and record what happens.

    python3 -I scripts/interop/run.py --mdux-source DIR --mdux-build DIR --medui DIR
                                      [--expected scripts/interop/expected.json] [--update]
                                      [--any-commit] [--render]

Configure the MduX build directory first; the script then brings the MduX tools it calls and the
TrustSC workspace up to date. The MduX and MedUI checkouts must be at the commits of pins.toml.
The comparison writes only to a temporary directory, and to `--expected` with `--update`.

Exit status: 0 the results match the record; 1 they differ (a new divergence, or a closed one whose
record must be updated) or the record does not name an issue for a divergence; 2 the comparison
could not be made (a build failure, a missing or crashing tool, a probe without output).
`--any-commit` compares checkouts that are not at the pins, for the weekly branch-head report.
`--render` adds the sections that need a Vulkan device (`rendered`, `evidence`); the job passes it,
and `--update` requires it.
"""

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True
from probes import PROBES  # noqa: E402
import record  # noqa: E402
import reference  # noqa: E402
import render  # noqa: E402

TRUSTSC = HERE.parent.parent


def trustsc_toolchain_id(tool):
    """What the tool names itself in a recipe (the version of its crate); it refuses another id."""
    version = tomllib.loads((TRUSTSC / "tools" / tool / "Cargo.toml").read_text())["package"]["version"]
    return f"{tool}-{version}"


MDUX_TOOLS = ["mdux-medui-check", "mdux-meduic", "mdux-textbake", "mdux-imagebake", "mdux-mlbake",
              "mdux-shaderbake", "mdux-scenariobake", "mdux-screenemit"]
# What the rendered frames and the evidence envelope need besides (`--render`; a Vulkan device).
RENDER_SECTIONS = {"rendered", "evidence"}
MDUX_RENDER_TOOLS = ["mdux-verify-bake", "mdux-verify-ui"]
TRUSTSC_TOOLS = ["trustsc-medui-check", "trustsc-screen-baker", "trustsc-font-baker",
                 "trustsc-image-baker", "trustsc-ml-baker", "trustsc-shader-baker"]


class ProbeError(Exception):
    """A probe could not run, so there is nothing to compare."""


class Run:
    def __init__(self, args, work):
        self.mdux = Path(args.mdux_source).resolve()
        self.build = Path(args.mdux_build).resolve()
        self.medui = Path(args.medui).resolve()
        self.rust = TRUSTSC / "target" / "debug"
        self.work = work

    def exec(self, argv, cwd):
        argv = [str(a) for a in argv]
        shown = self.clean(" ".join(argv))
        try:
            done = subprocess.run(argv, cwd=cwd, capture_output=True, text=True,
                                  timeout=600, errors="replace")
        except (OSError, subprocess.TimeoutExpired) as error:
            raise ProbeError(f"cannot run `{shown}`: {self.clean(str(error))}") from error
        # A signal, a Rust panic, or a shell that could not start the program is not a verdict.
        if done.returncode < 0 or done.returncode in (101, 126, 127):
            raise ProbeError(f"`{shown}` crashed or could not start (exit {done.returncode}): "
                             f"{self.clean(done.stderr)[-1000:]}")
        if not (done.stdout.strip() or done.stderr.strip()):
            raise ProbeError(f"`{shown}` printed nothing (exit {done.returncode})")
        return done.returncode, done.stdout, done.stderr

    def clean(self, text):
        for path, name in ((self.work, "<tmp>"), (self.mdux, "<mdux>"), (self.build, "<mdux-build>"),
                           (self.medui, "<medui>"), (TRUSTSC, "<trustsc>")):
            text = text.replace(str(path), name)
        return text

    def first_line(self, out, err):
        for text in (err, out):
            lines = [l.strip() for l in self.clean(text).splitlines() if l.strip()]
            if not lines:
                continue
            if lines[0] == "{":
                try:
                    found = json.loads(text).get("findings", [])
                    errors = [f for f in found if f.get("severity") == "error"] or found
                    return f"{errors[0]['code']} {self.clean(errors[0]['message'])}"[:240]
                except (ValueError, KeyError, IndexError):
                    pass
            return " ".join(lines[:3])[:240]
        return ""

    def outcome(self, argv, cwd, writes=()):
        """Exit status and first message; on success, the digest of every file the tool wrote."""
        code, out, err = self.exec(argv, cwd)
        result = {"exit": code, "says": self.first_line(out, err)}
        if code == 0 and writes:
            files = [f for w in writes for f in (sorted(w.rglob("*")) if w.is_dir() else [w])]
            recipes = [r for r in (Path(a) if isinstance(a, (str, Path)) else None for a in argv)
                       if r is not None and r.suffix == ".toml"]
            recipes = [r if r.is_absolute() else Path(cwd) / r for r in recipes]
            result["outputs"] = {f.name: _output_digest(f, recipes) for f in files if f.is_file()}
            if not result["outputs"]:
                raise ProbeError(f"`{self.clean(' '.join(map(str, argv)))}` succeeded but wrote nothing")
        return result

    def tracked(self, root, *patterns):
        """The files of the pinned commit that match, never what else the checkout holds."""
        code, out, _ = self.exec(["git", "ls-files", "-z", "--",
                                  *(f":(glob){p}" for p in patterns)], root)
        if code or not out:
            raise ProbeError(f"git ls-files found nothing for {patterns} in {root}")
        return [root / name for name in sorted(out.split("\0")) if name]

    def mtool(self, name):
        return self.build / "tools" / name

    def ttool(self, name):
        return self.rust / name

    # -- .medui ---------------------------------------------------------------------------------

    def check(self, argv):
        code, out, err = self.exec(argv, TRUSTSC)
        try:
            findings = json.loads(out)["findings"]
            errors = [f"{f['code']}@{f.get('line')}:{f.get('column')}" for f in findings
                      if f.get("severity") == "error"]
        except (ValueError, KeyError, TypeError, AttributeError) as error:
            raise ProbeError(f"no JSON findings from `{self.clean(' '.join(map(str, argv)))}`: "
                             f"{self.first_line(out, err)}") from error
        if (code == 0) == bool(errors):
            raise ProbeError(f"`{self.clean(' '.join(map(str, argv)))}` exit {code} contradicts "
                             f"its {len(errors)} errors")
        return {"exit": code, "errors": errors}

    def medui_sources(self):
        sources = {}
        for label, root, pattern in (("mdux", self.mdux, "**/*.medui"), ("trustsc", TRUSTSC, "**/*.medui"),
                                     ("medui", self.medui, "conformance/**/*.medui")):
            for path in self.tracked(root, pattern):
                sources[f"{label}/{path.relative_to(root).as_posix()}"] = path
        probes = self.work / "probes"
        probes.mkdir()
        for name, text in PROBES.items():
            path = probes / f"{name}.medui"
            path.write_bytes(text.encode())
            sources[f"probe/{name}"] = path
        return sources

    def medui_matrix(self):
        return {name: {"mdux": self.check([self.mtool("mdux-medui-check"), path, "--format=json"]),
                       "trustsc": self.check([self.ttool("trustsc-medui-check"), "--format=json", path])}
                for name, path in self.medui_sources().items()}

    # -- probes that need resources: the same constructs compiled by mdux-meduic through a recipe --

    def compiled(self):
        root = self.scratch("c/root")
        shutil.copytree(self.mdux / "generated", root / "generated")
        recipe = (self.mdux / "recipes/screen/endoscope-monitor.toml").read_text()
        source_line = 'source        = "recipes/screen/endoscope-monitor/EndoscopeMonitor.medui"'
        if source_line not in recipe:
            raise ProbeError("MduX endoscope-monitor recipe changed shape")
        recipe = recipe.replace(source_line, 'source        = "probe.medui"')
        recipe = recipe.replace('"endoscope-monitor"', '"probe"')
        # mdux-meduic refuses a table the screen does not use, so each probe gets only its own.
        head, *tables = re.split(r"(?m)^(?=\[)", recipe)
        tables = {t[1:t.index("]")]: t for t in tables}
        results = {}
        for name in ("minimal", "empty-screen", "overlay-covers-button", "overlay-covers-critical",
                     "overlay-covers-golden", "status-count-mismatch", "image-size-mismatch",
                     "two-fields-per-line", "field-repeated", "layout-horizontal"):
            text = PROBES[name].replace("800px, 600px", "1280px, 720px")
            for trustsc_id, mdux_id in (("STR-HELLO-WORLD", "STR-EM-TITLE"), ("STR-NS-ACK", "STR-EM-HALT"),
                                        ("STR-NS-ALERT", "STR-EM-CLASS-0"), ("STR-NS-FAULT", "STR-EM-CLASS-1"),
                                        ("LOGO-ACME", "brand-mark")):
                text = text.replace(trustsc_id, mdux_id)
            (root / "probe.medui").write_text(text)
            used = ["package", "budget"] + (["text"] if "t(" in text else []) + (
                ["images"] if "img(" in text else [])
            (root / "probe.toml").write_text(head + "".join(tables[t] for t in used))
            results[name] = self.outcome(
                [self.mtool("mdux-meduic"), "bake", "probe.toml", f"out-{name}"], root,
                [root / f"out-{name}"])
        return results

    # -- layout: one image-only screen, same source, solved by both compilers --------------------

    def layout(self):
        root = self.scratch("l/root")
        magic, width, height, _, pixels = (
            TRUSTSC / "assets/images/acme-logo/logo-acme-144x48.ppm").read_bytes().split(maxsplit=4)
        width, height = int(width), int(height)
        if magic != b"P6" or len(pixels) != width * height * 3:
            raise ProbeError("TrustSC logo is no longer a plain P6")
        qoi = b"qoif" + width.to_bytes(4, "big") + height.to_bytes(4, "big") + b"\x03\x00"
        qoi += b"".join(b"\xfe" + pixels[i:i + 3] for i in range(0, len(pixels), 3))
        (root / "logo.qoi").write_bytes(qoi + b"\x00" * 7 + b"\x01")
        (root / "image.toml").write_text(
            '[package]\nid = "logo-acme"\nsource = "logo.qoi"\nsidecar = "pixels.rgba"\n')
        code, out, err = self.exec([self.mtool("mdux-imagebake"), "bake", "image.toml",
                                    "generated/image/logo-acme"], root)
        if code:
            raise ProbeError(f"cannot bake the logo with mdux-imagebake: {out}{err}")
        source = TRUSTSC / "examples/container_layout/container_layout.medui"
        (root / "screen.medui").write_text(source.read_text().replace("LOGO-ACME", "logo-acme"))
        (root / "screen.toml").write_text(
            '[package]\nid = "containerlayout"\nsource = "screen.medui"\nsurfaceWidth = 528\n'
            'surfaceHeight = 400\n[budget]\nmaxVertices = 512\nmaxIndices = 768\nmaxCommands = 16\n'
            '[images]\npackages = ["generated/image/logo-acme/package.json"]\n')
        compiled = self.outcome([self.mtool("mdux-meduic"), "bake", "screen.toml", "out"], root)
        if compiled["exit"]:
            return {"container_layout": {"mdux": compiled}}

        def rects(document):
            return {n["id"]: [n["bounds"][k] for k in ("x", "y", "width", "height")]
                    for n in document["nodes"]}

        theirs = rects(json.loads((root / "out/package.json").read_text()))
        ours = rects(json.loads(self.exec(
            [self.ttool("trustsc-medui-check"), "--dump-ir", source], TRUSTSC)[1]))
        if not theirs or not ours:
            raise ProbeError("the layout comparison solved no node")
        return {"container_layout": {"nodes": len(ours), "same order": list(theirs) == list(ours),
                "differing rectangles": {k: {"mdux": theirs.get(k), "trustsc": ours.get(k)}
                                         for k in sorted(set(theirs) | set(ours))
                                         if theirs.get(k) != ours.get(k)}}}

    # -- the common reference screen: one source, compiled by both, geometry compared ------------

    def reference(self):
        root = self.scratch("ref/root")
        tracked = [*self.tracked(self.mdux, "generated/shader/**/*"),
                   self.mdux / "medui-conformance.toml"]
        results = {}
        for name, argv, output in reference.prepare(self.mdux, tracked, root):
            results[f"mdux bake {name}"] = self.outcome(
                [self.mtool(argv[0]), *argv[1:]], root, [output])
        if any(r["exit"] for r in results.values()):
            return results
        code, out, err = self.exec(
            [self.ttool("trustsc-medui-check"), "--dump-ir", reference.SOURCE], TRUSTSC)
        if code:
            raise ProbeError(f"TrustSC does not compile the reference screen: "
                             f"{self.first_line(out, err)}")
        return {**results, **reference.geometry(root, json.loads(out))}

    # -- input: the scenario vocabularies, pointer presses and keyboard operation ----------------

    SCENARIO = ("scenario {id}\nscreen reference-screen\nversion 1\nclock 2026-12-06 08:00:00\n"
                "{body}\nadvance\n")
    DIRECTIVES = ("pointer down acknowledge", "pointer up acknowledge", "pointer move acknowledge",
                  "pointer cancel acknowledge", "key FocusNext", "key FocusPrev", "key Commit",
                  "key Cancel", "key Tab", "text A", "focus enter patient-id", "focus leave patient-id")

    def baked_reference(self, name):
        """An MduX artifact root holding the baked reference screen, for the probes that need it."""
        root = self.scratch(f"{name}/root")
        tracked = [*self.tracked(self.mdux, "generated/shader/**/*"), self.mdux / "medui-conformance.toml"]
        for step, argv, output in reference.prepare(self.mdux, tracked, root):
            result = self.outcome([self.mtool(argv[0]), *argv[1:]], root, [output])
            if result["exit"]:
                raise ProbeError(f"mdux bake {step} failed: {result['says']}")
        return root

    def input(self):
        root = self.baked_reference("in")
        results = {}

        # Pointer presses: the pixel MduX's scenario compiler resolves for a control, given to
        # TrustSC's press resolution on the same screen.
        scenario = root / "mdux/reference-presses.scenario"
        code, out, err = self.exec([self.mtool("mdux-scenariobake"), "bake",
                                    "mdux/scenario.toml", "out-presses"], root)
        if code:
            raise ProbeError(f"mdux-scenariobake refuses the reference scenario: {self.first_line(out, err)}")
        steps = json.loads((root / "out-presses/scenario.json").read_text())["steps"]
        nodes = re.findall(r"(?m)^pointer (?:down|up) (\S+)", scenario.read_text())
        points = [s["pointer"] for s in steps if s["kind"] == "pointer"]
        if len(nodes) != len(points) or not points:
            raise ProbeError("the reference scenario's pointer steps do not match its directives")
        resolved = {}
        for node, point in zip(nodes, points):
            resolved.setdefault(node, (point["x"], point["y"]))
            if resolved[node] != (point["x"], point["y"]):
                raise ProbeError(f"mdux resolves {node} to two pixels")
        code, out, err = self.exec(
            [self.ttool("reference_screen"),
             "--input-probe=" + ";".join(f"{x},{y}" for x, y in resolved.values())], TRUSTSC)
        if code:
            raise ProbeError(f"reference_screen --input-probe failed: {self.first_line(out, err)}")
        lines = [l.split() for l in out.splitlines()]
        found = {(int(l[1]), int(l[2])): " ".join(l[3:]) for l in lines if l[0] == "press"}
        for node, point in resolved.items():
            results[f"pointer press at the pixel mdux resolves for {node}"] = {
                "mdux": list(point), "trustsc": found[point]}
        order = [l[1:] for l in lines if l[0] == "focus-order"]
        if len(order) != 1:
            raise ProbeError("reference_screen --input-probe printed no focus order")

        # Keyboard operation: whether MduX at this commit has it, and TrustSC's traversal.
        screen = (self.mdux / "include/mdux/medui/Screen.cppm").read_text()
        results["keyboard operation of buttons"] = {
            "mdux": {"KeyboardOperator in include/mdux/medui/Screen.cppm": "KeyboardOperator" in screen},
            "trustsc": {"focus order": order[0]}}

        # Scenario vocabulary: what each format can say about input.
        accepted = {}
        for index, directive in enumerate(self.DIRECTIVES):
            body = self.SCENARIO.format(id=f"directive-{index}", body=directive)
            (root / "directive.scenario").write_text(body)
            (root / "directive.toml").write_text(
                f'[package]\nid = "directive-{index}"\nsource = "directive.scenario"\n'
                'screen = "reference-screen"\n')
            code, out, err = self.exec([self.mtool("mdux-scenariobake"), "bake", "directive.toml",
                                        f"out-directive-{index}"], root)
            accepted[directive] = "baked" if code == 0 else self.first_line(out, err)
        schema = json.loads((TRUSTSC / "docs/recipes/scenario.schema.json").read_text())
        kinds = schema["properties"]["step"]["items"]["properties"]["event"]["properties"]["kind"]["enum"]
        results["scenario input directives"] = {
            "mdux": accepted,
            "trustsc": {"event kinds": kinds, "steps": sorted(
                schema["properties"]["step"]["items"]["properties"])}}
        return results

    # -- rendered frames and evidence envelopes (a Vulkan device) -----------------------------------

    def rendered(self):
        """The `rendered` and `evidence` sections: both projects render and verify the reference
        screen, and the frames, obligations and envelopes are compared."""
        root = self.baked_reference("rd")
        for argv in (["mdux-verify-bake", "bake", "mdux/screen.toml", reference.SCREEN],
                     ["mdux-verify-ui", f"--screen={root / reference.SCREEN}", "--locales=all",
                      f"--medui-evidence-out={root / 'evidence'}",
                      f"--frame-image-dir={root / 'frames'}"]):
            code, out, err = self.exec([self.mtool(argv[0]), *argv[1:]], root)
            if code:
                raise ProbeError(f"{argv[0]} failed (exit {code}): {self.first_line(out, err)}")
        output = self.scratch("rd/trustsc")
        code, out, err = self.exec(
            [self.ttool("reference_screen"), f"--verify-ui={output / 'verification'}", "--locales=all",
             f"--medui-evidence-out={output / 'evidence'}"], TRUSTSC)
        if code:
            raise ProbeError(f"reference_screen --verify-ui failed (exit {code}): "
                             f"{self.first_line(out, err)}")
        says = [l for l in self.clean(out + err).splitlines() if l.startswith("medui-evidence ")]
        if len(says) != 1:
            raise ProbeError("reference_screen did not say what it did with the evidence envelope")
        frames = list(output.glob("verification/*/en-US/screenshot.ppm"))
        if len(frames) != 1:
            raise ProbeError("reference_screen wrote no en-US frame")
        committed = json.loads(
            (TRUSTSC / "generated/screens/ReferenceScreen/verification.json").read_text())
        say = says[0].split(" ", 2)[2] if says[0].count(" ") >= 2 else says[0]
        written = list((output / "evidence").glob("*.medui-evidence.json"))
        if len(written) > 1 or (written and "not written" in say) or (not written and "not written" not in say):
            raise ProbeError(f"reference_screen says `{say}` and wrote {len(written)} envelope(s)")
        logo = TRUSTSC / "docs/parity/reference-screen/resources/logo/logo-acme-144x48.ppm"
        return {
            "rendered": render.rendered((root / "frames/reference-screen.en-US.frame.png").read_bytes(),
                                        frames[0].read_bytes(), logo.read_bytes()),
            "evidence": render.evidence(root, {"outcomes": committed["outcomes"], "envelope": say,
                                               "rows": render.envelope_rows(written[0]) if written else []})}

    # -- recipes: each project's own files given to the other's tool ----------------------------

    def scratch(self, name):
        path = self.work / name
        path.mkdir(parents=True)
        return path

    def recipes(self):
        results = {}
        to_rust = {"font": "trustsc-font-baker", "text": "trustsc-font-baker",
                   "image": "trustsc-image-baker", "model": "trustsc-ml-baker",
                   "screen": "trustsc-screen-baker", "shader": "trustsc-shader-baker",
                   "scenario": None}
        for kind, tool in to_rust.items():
            for recipe in self.tracked(self.mdux, f"recipes/{kind}/*.toml"):
                key = f"mdux {recipe.relative_to(self.mdux).as_posix()}"
                if tool is None:
                    results[key] = {"tool": "none", "says": "TrustSC has no scenario compiler"}
                    continue
                out = self.scratch(f"r/{kind}-{recipe.stem}")
                target = [out] if kind == "shader" else [out / "package.json"]
                results[key] = {"tool": tool, **self.outcome(
                    [self.ttool(tool), "bake", recipe, *target, out / "report.json"], self.mdux, [out])}
        to_mdux = {"font": "mdux-textbake", "image": "mdux-imagebake", "ml": "mdux-mlbake",
                   "screen": "mdux-meduic", "shader": "mdux-shaderbake"}
        for kind, tool in to_mdux.items():
            for recipe in self.tracked(TRUSTSC, f"tools/trustsc-{kind}-baker/fixtures/*.toml"):
                key = f"trustsc {recipe.relative_to(TRUSTSC).as_posix()}"
                out = self.scratch(f"r/{tool}-{recipe.stem}")
                results[key] = {"tool": tool,
                                **self.outcome([self.mtool(tool), "bake", recipe, out], TRUSTSC, [out])}
        for toml in self.tracked(TRUSTSC, "examples/*/verify/scenarios/*.toml"):
            out = self.scratch(f"r/scenario-{toml.stem}")
            results[f"trustsc {toml.relative_to(TRUSTSC).as_posix()}"] = {
                "tool": "mdux-scenariobake",
                **self.outcome([self.mtool("mdux-scenariobake"), "bake", toml, out], TRUSTSC, [out])}
        manual = TRUSTSC / "examples/class_c_monitor/manual.toml"
        results[f"trustsc {manual.relative_to(TRUSTSC).as_posix()}"] = {
            "tool": "none", "says": "MduX has no manual generator"}
        return results

    # -- raw assets: the same source file wrapped in the other project's recipe -----------------

    def assets(self):
        results = {}

        def put(directory, name, text):
            path = directory / name
            path.write_text(text)
            return path

        # TrustSC font baker on MduX's DejaVu, and mdux-textbake on TrustSC's Roboto.
        d = self.scratch("a/font")
        dejavu = self.mdux / "recipes/font/dejavu-ui/DejaVuSans.ttf"
        (d / "Roboto-Regular.ttf").write_bytes(
            (TRUSTSC / "assets/fonts/roboto/Roboto-Regular.ttf").read_bytes())
        put(d, "font.toml", '[package]\nid = "roboto-ui"\nsource = "Roboto-Regular.ttf"\n'
            'sidecar = "atlas.bin"\npixelSize = 16\n[locales]\nids = ["en-US"]\n[charset]\n'
            'names = ["ascii"]\nfirstCodePoints = [32]\nlastCodePoints = [126]\n')
        results["Roboto-Regular.ttf in mdux-textbake"] = self.outcome(
            [self.mtool("mdux-textbake"), "bake", "font.toml", "out"], d, [d / "out"])
        (d / "DejaVuSans.ttf").write_bytes(dejavu.read_bytes())
        manifest = (TRUSTSC / "assets/fonts/roboto/font-manifest.toml").read_text()
        digest = _sha256(dejavu)
        manifest = manifest.replace("Roboto-Regular.ttf", "DejaVuSans.ttf")
        manifest = re.sub(r'source_sha256 = "[0-9a-f]{64}"', f'source_sha256 = "{digest}"', manifest)
        manifest = re.sub(r"source_bytes = \d+", f"source_bytes = {dejavu.stat().st_size}", manifest)
        for name in ("LICENSE", "NOTICE", "UPSTREAM-README.md", "HINTED-README.txt", "provenance.toml"):
            (d / name).write_bytes((TRUSTSC / "assets/fonts/roboto" / name).read_bytes())
        put(d, "font-manifest.toml", manifest)
        fixture = (TRUSTSC / "tools/trustsc-font-baker/fixtures/roboto-demo.toml").read_text()
        fixture = re.sub(r'manifest = "[^"]*"', 'manifest = "font-manifest.toml"', fixture)
        recipe = put(d, "dejavu.toml", fixture)
        results["DejaVuSans.ttf in trustsc-font-baker (roboto-demo strings)"] = self.outcome(
            [self.ttool("trustsc-font-baker"), "bake", recipe, d / "package.json", d / "report.json"], d,
            [d / "package.json", d / "report.json"])

        # Images: MduX takes QOI, TrustSC takes PPM.
        d = self.scratch("a/image")
        (d / "logo.ppm").write_bytes(
            (TRUSTSC / "assets/images/acme-logo/logo-acme-144x48.ppm").read_bytes())
        put(d, "image.toml", '[package]\nid = "logo-acme"\nsource = "logo.ppm"\nsidecar = "pixels.rgba"\n')
        results["PPM in mdux-imagebake"] = self.outcome(
            [self.mtool("mdux-imagebake"), "bake", "image.toml", "out"], d, [d / "out"])
        qoi = self.mdux / "recipes/image/brand-mark/brand-mark.qoi"
        (d / "brand-mark.qoi").write_bytes(qoi.read_bytes())
        header = qoi.read_bytes()[:12]
        width, height = int.from_bytes(header[4:8], "big"), int.from_bytes(header[8:12], "big")
        put(d, "Cargo.toml", "[workspace]\n")  # the baker resolves paths from the workspace root
        put(d, "image-manifest.toml",
            'schema_version = 1\nmanifest_kind = "trustsc-image-asset"\nasset_id = "brand-mark"\n'
            'license = "CC0-1.0"\n[asset]\nsource_file = "brand-mark.qoi"\nsource_format = "qoi"\n'
            f'source_sha256 = "{_sha256(qoi)}"\nwidth = {width}\nheight = {height}\n'
            'intended_usage = "interop"\n[provenance]\norigin = "MduX"\ngenerator = "MduX"\n')
        put(d, "trustsc.toml", f'toolchain_id = "{trustsc_toolchain_id("trustsc-image-baker")}"\n'
            'image_id = "BRAND-MARK"\nmanifest = "image-manifest.toml"\n')
        results["QOI in trustsc-image-baker"] = self.outcome(
            [self.ttool("trustsc-image-baker"), "bake", d / "trustsc.toml", d / "package.json",
             d / "report.json"], d, [d / "package.json", d / "report.json"])

        # Models: MduX takes safetensors, TrustSC takes inline weights or imports safetensors.
        d = self.scratch("a/model")
        for name in ("ecg-demo", "ecg-demo-alt"):
            tensors = self.mdux / f"recipes/model/ecg-demo/{name}.safetensors"
            names = ["conv1.weight", "conv1.bias", "conv2.weight", "conv2.bias", "dense.weight", "dense.bias"]
            mapping = put(d, f"{name}-map.toml", "".join(
                f'[[tensor]]\nsafetensors_name = "{n}"\nid = "{n}"\n' for n in names))
            code, out, err = self.exec([self.ttool("trustsc-ml-baker"), "import", tensors, mapping], d)
            results[f"{name}.safetensors in trustsc-ml-baker import"] = {
                "exit": code, "says": "" if code == 0 else self.first_line(out, err),
                # The imported weights; the printed fragment names the checkout, so that is masked.
                **({"printed": hashlib.sha256(self.clean(out).encode()).hexdigest()} if code == 0 else {})}

        # The imported weights in a TrustSC recipe of the same architecture as MduX's ecg-demo.
        # The recipe's digest enters the package digest, so it must not name a checkout path.
        tensors = d / "ecg-demo.safetensors"
        tensors.write_bytes((self.mdux / "recipes/model/ecg-demo/ecg-demo.safetensors").read_bytes())
        names = ["conv1.weight", "conv1.bias", "conv2.weight", "conv2.bias", "dense.weight", "dense.bias"]
        conv = ('[[layers]]\nkind = "conv1d"\nweights_id = "{0}.weight"\nbias_id = "{0}.bias"\n'
                'in_channels = {1}\nout_channels = {2}\nkernel = {3}\nstride = 1\npadding = 0\n'
                '[[layers]]\nkind = "relu"\n')
        recipe = put(d, "ecg.toml",
                     'model_id = "ECG-DEMO"\ntoolchain_id = "rust-1.87.0+locked"\ngolden_seed = 20260803\n'
                     'golden_vector_count = 4\n[input]\nlength = 180\nchannels = 1\n[output]\nclasses = 4\n'
                     'labels = ["A", "B", "C", "D"]\n' + conv.format("conv1", 1, 8, 9)
                     + '[[layers]]\nkind = "max_pool1d"\nwindow = 4\nstride = 4\n' + conv.format("conv2", 8, 16, 5)
                     + '[[layers]]\nkind = "flatten"\n[[layers]]\nkind = "dense"\nweights_id = "dense.weight"\n'
                     'bias_id = "dense.bias"\nin_features = 624\nout_features = 4\n[[layers]]\nkind = "softmax"\n'
                     f'[weights]\nsource = "safetensors"\npath = "{tensors.name}"\nsha256 = "{_sha256(tensors)}"\n'
                     + "".join(f'[[weights.tensor_map]]\nsafetensors_name = "{n}"\nid = "{n}"\n' for n in names))
        results["ecg-demo architecture and weights rewritten as a TrustSC recipe"] = self.outcome(
            [self.ttool("trustsc-ml-baker"), "bake", recipe, d / "package.json", d / "report.json"], d,
            [d / "package.json", d / "report.json"])

        # Shaders: MduX bakes committed SPIR-V, TrustSC compiles GLSL.
        d = self.scratch("a/shader")
        shaders = self.mdux / "recipes/shader/mdux-ui"
        for name in ("ui.vert", "ui.frag"):
            (d / name).write_bytes((shaders / name).read_bytes())
        recipe = put(d, "shader.toml", 'shader_dir = "."\n'
                     '[[shaders]]\nsource = "ui.vert"\nkind = "vertex"\noutput = "ui.vert.spv"\n'
                     '[[shaders]]\nsource = "ui.frag"\nkind = "fragment"\noutput = "ui.frag.spv"\n')
        results["MduX ui GLSL in trustsc-shader-baker"] = self.outcome(
            [self.ttool("trustsc-shader-baker"), "bake", recipe, d / "out", d / "report.json"], d,
            [d / "out", d / "report.json"])
        for name in ("flat.vert.spv", "flat.frag.spv"):
            (d / name).write_bytes(
                (TRUSTSC / "adapters/trustsc-vulkan-winit/shaders/generated" / name).read_bytes())
        put(d, "spv.toml", '[package]\nid = "trustsc-flat"\nsidecar = "shaders.spv"\n[modules]\n'
            'ids = ["flat.vert", "flat.frag"]\nsources = ["flat.vert.spv", "flat.frag.spv"]\n')
        results["TrustSC SPIR-V in mdux-shaderbake"] = self.outcome(
            [self.mtool("mdux-shaderbake"), "bake", "spv.toml", "spv-out"], d, [d / "spv-out"])
        return results

    # -- committed artifacts --------------------------------------------------------------------

    def artifacts(self):
        results = {}
        for package in self.tracked(TRUSTSC, "generated/screens/*/package.json"):
            out = self.scratch(f"e/{package.parent.name}")
            results[f"TrustSC screen {package.parent.name} in mdux-screenemit"] = self.outcome(
                [self.mtool("mdux-screenemit"), package, out], TRUSTSC, [out])
        for package in self.tracked(self.mdux, "generated/screen/*/package.json"):
            name = package.parent.name
            recipe = tomllib.loads((self.mdux / f"recipes/screen/{name}.toml").read_text())
            source = (self.mdux / recipe["package"]["source"]).read_text()
            screen_id = re.search(r"^Screen\s+([\w-]+)", source, re.M).group(1)
            out = self.scratch(f"e/mdux-{name}")
            wrapper = out / "recipe.toml"
            wrapper.write_text(
                f'toolchain_id = "{trustsc_toolchain_id("trustsc-screen-baker")}"\nscreen_id = "{screen_id}"\n'
                f'source = "{recipe["package"]["source"]}"\n'
                f'surface_width = {recipe["package"]["surfaceWidth"]}\n'
                f'surface_height = {recipe["package"]["surfaceHeight"]}\n')
            results[f"MduX screen {name} source through trustsc-screen-baker verify"] = self.outcome(
                [self.ttool("trustsc-screen-baker"), "verify", wrapper, package,
                 package.parent / "report.json"], self.mdux)
        shapes = {}
        for label, root in (("mdux", self.mdux / "generated"), ("trustsc", TRUSTSC / "generated")):
            patterns = (["generated/*/*/*.json"] if label == "mdux" else
                        [f"generated/{k}/*/*.json" for k in ("screens", "fonts", "images", "models", "scenarios")])
            for path in self.tracked(root.parent, *patterns):
                document = json.loads(path.read_text())
                keys = sorted(document) if isinstance(document, dict) else ["<array>"]
                shapes.setdefault(f"{label} {path.parts[-3]}/{path.name}", set()).update(keys)
        results["top-level keys of committed documents"] = {k: sorted(v) for k, v in sorted(shapes.items())}
        return results

    # -- command lines --------------------------------------------------------------------------

    def cli(self):
        results = {}
        pairs = {"medui-check": ("mdux-medui-check", "trustsc-medui-check"),
                 "compiler": ("mdux-meduic", "trustsc-screen-baker"),
                 "text": ("mdux-textbake", "trustsc-font-baker"),
                 "image": ("mdux-imagebake", "trustsc-image-baker"),
                 "model": ("mdux-mlbake", "trustsc-ml-baker"),
                 "shader": ("mdux-shaderbake", "trustsc-shader-baker")}
        for pair, (m, t) in pairs.items():
            for argv in (["--help"], ["--format=json"], ["--grammar"], ["--explain", "MEDUI-E010"]):
                if argv[0] in ("--grammar", "--explain") and pair not in ("medui-check", "compiler"):
                    continue
                key = f"{pair} {' '.join(argv)}"
                results[key] = {
                    "mdux": self.exec([self.mtool(m), *argv], TRUSTSC)[0],
                    "trustsc": self.exec([self.ttool(t), *argv], TRUSTSC)[0]}
        mdux = json.loads((self.mdux / "docs/tools/manifest.json").read_text())["tools"]
        trustsc = json.loads((TRUSTSC / "docs/tools/manifest.json").read_text())["tools"]
        for label, tools in (("mdux", mdux), ("trustsc", trustsc)):
            results[f"{label} tools and options"] = {
                t["name"]: sorted(t.get("options", [])) for t in tools}
        return results

    # -- the contract and the tables -------------------------------------------------------------

    def contract(self):
        results = {}
        for label, root in (("mdux", self.mdux), ("trustsc", TRUSTSC)):
            manifest = tomllib.loads((root / "medui-conformance.toml").read_text())
            results[f"{label} manifest"] = manifest
        grammar = {"mdux": self.mdux / "docs/medui/grammar.json",
                   "trustsc": TRUSTSC / "docs/dsl/grammar.json"}
        g = {k: json.loads(v.read_text()) for k, v in grammar.items()}
        for label, tool in (("mdux", self.mtool("mdux-meduic")), ("trustsc", self.ttool("trustsc-medui-check"))):
            results[f"{label} committed grammar matches the tool"] = (
                json.loads(self.exec([tool, "--grammar"], TRUSTSC)[1]) == g[label])

        def fields(doc):
            return {f"{c['name']}.{f['name']}": f"{f['domain']}{' required' if f['required'] else ''}"
                    for c in doc["components"] for f in c.get("fields", [])}

        for title, view in (("component fields", fields),
                            ("named values", lambda d: {k: ", ".join(v) for k, v in d["namedValues"].items()}),
                            ("theme token names", lambda d: {t: "listed" for t in d["themeTokens"]}),
                            ("diagnostic codes", lambda d: {x["code"]: x["severity"] for x in d["diagnostics"]})):
            a, b = view(g["mdux"]), view(g["trustsc"])
            results[f"differing {title}"] = {k: {"mdux": a.get(k), "trustsc": b.get(k)}
                                             for k in sorted(set(a) | set(b)) if a.get(k) != b.get(k)}

        # Theme RGBA is in neither grammar: read from the two governed tables.
        number = r"([0-9.]+)F?"
        entry = rf'"(Theme\.Colors\.\w+)",(?: \.value =)? [\[{{]{number}, {number}, {number}, {number}[\]}}]'
        tables = {}
        for label, path in (("mdux", self.mdux / "include/mdux/medui/Schema.cppm"),
                            ("trustsc", TRUSTSC / "crates/trustsc-ui/src/lib.rs")):
            tables[label] = {m[0]: [float(x) for x in m[1:]] for m in re.findall(entry, path.read_text())}
            if len(tables[label]) != 8:
                raise ProbeError(f"theme table of {label} not found")
        results["theme RGBA"] = {token: {k: v[token] for k, v in tables.items()}
                                 for token in sorted(tables["trustsc"])}
        return results


def _sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


# What a tool writes into its report about itself: MduX's `"toolVersion": "0.9.0"`, TrustSC's
# `toolchain_id = "trustsc-font-baker-0.8.0"` (also required in a screen or image recipe). A release
# changes these and nothing else, so they must not count as a difference between two commits.
# The tool name, and every other byte, still do.
TOOL_VERSION = "<tool-version>"
_TOOL_VERSIONS = (
    (re.compile(rb'("toolVersion"\s*:\s*")[^"]*(")'), rb"\1" + TOOL_VERSION.encode() + rb"\2"),
    (re.compile(rb'(toolchain_id"?\s*[:=]\s*"trustsc-[\w-]+?)-\d+\.\d+\.\d+[-+.\w]*(")'),
     rb"\1-" + TOOL_VERSION.encode() + rb"\2"),  # a pre-release or build suffix is part of it
)


def without_tool_version(data):
    for pattern, replacement in _TOOL_VERSIONS:
        data = pattern.sub(replacement, data)
    return data


def _output_digest(path, recipes=()):
    """The digest of what the tool wrote; a report is compared without the tool version, and
    without the effect of that version on the digest of a recipe that names it."""
    data = path.read_bytes()
    if path.name == "report.json":
        data = without_tool_version(data)
        for recipe in recipes:
            if recipe.is_file():
                raw = recipe.read_bytes()
                data = data.replace(hashlib.sha256(raw).hexdigest().encode(),
                                    hashlib.sha256(without_tool_version(raw)).hexdigest().encode())
    return hashlib.sha256(data).hexdigest()


def build_tools(mdux, build, render=False):
    """Bring both sets of binaries up to date, so that a stale or unrelated build cannot be compared."""
    cache = build / "CMakeCache.txt"
    home = re.search(r"^CMAKE_HOME_DIRECTORY:INTERNAL=(.*)$",
                     cache.read_text() if cache.is_file() else "", re.M)
    if not home or Path(home.group(1)).resolve() != mdux:
        raise ProbeError(f"{build} is not a build of {mdux}")
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
    rust = [*TRUSTSC_TOOLS, "reference_screen"]
    for argv in (["cmake", "--build", build, "--target", *MDUX_TOOLS, *(MDUX_RENDER_TOOLS if render else [])],
                 [cargo, "build", "--locked", "--target-dir", TRUSTSC / "target",
                  *(a for tool in rust for a in ("-p", tool))]):
        try:
            done = subprocess.run([str(a) for a in argv], cwd=TRUSTSC, capture_output=True,
                                  text=True, errors="replace")
        except OSError as error:
            raise ProbeError(f"build failed: cannot run {argv[0]}: {error}") from error
        if done.returncode:
            raise ProbeError(f"build failed: {done.stdout[-4000:]}{done.stderr[-4000:]}")


def check_checkouts(args, pins):
    for name, path in (("mdux", args.mdux_source), ("medui", args.medui)):
        def git(*argv):
            done = subprocess.run(["git", "-C", str(path), *argv], capture_output=True, text=True)
            if done.returncode:
                raise ProbeError(f"git failed in the {name} checkout: {done.stderr.strip()}")
            return done.stdout.strip()

        head = git("rev-parse", "HEAD")
        if args.any_commit:
            print(f"{name} checkout is at {head}")
        elif head != pins[name]["commit"]:
            raise ProbeError(f"{name} checkout is at {head}, pins.toml names {pins[name]['commit']}")
        dirty = git("status", "--porcelain", "--untracked-files=no")
        if dirty:
            raise ProbeError(f"the {name} checkout has local changes:\n{dirty}")
    check_own_medui_pin(Path(args.mdux_source), pins, args.any_commit)


def check_own_medui_pin(mdux, pins, any_commit):
    """The MedUI commit MduX itself pins is the one pins.toml documents (the pins may differ)."""
    named = tomllib.loads((mdux / "medui-conformance.toml").read_text()).get("commit")
    if any_commit:
        print(f"MduX pins MedUI {named}; the corpus is read from {pins['medui']['commit']}")
    elif named != pins["mdux"]["own_medui_commit"]:
        raise ProbeError(f"the MduX checkout pins MedUI {named}, pins.toml documents "
                         f"{pins['mdux']['own_medui_commit']} as its own pin")


def observe(args):
    """Build both sides and run every probe."""
    check_checkouts(args, tomllib.loads((HERE / "pins.toml").read_text()))
    build_tools(Path(args.mdux_source).resolve(), Path(args.mdux_build).resolve(), args.render)
    with tempfile.TemporaryDirectory(prefix="interop-") as tmp:
        run = Run(args, Path(tmp).resolve())
        observed = {"medui": run.medui_matrix(), "compiled": run.compiled(), "layout": run.layout(),
                    "reference": run.reference(), "input": run.input(), "recipes": run.recipes(),
                    "assets": run.assets(), "artifacts": run.artifacts(), "cli": run.cli(),
                    "contract": run.contract()}
        if args.render:
            observed.update(run.rendered())
        return observed


def main(argv=None, observe=observe):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--mdux-source", required=True)
    parser.add_argument("--mdux-build", required=True)
    parser.add_argument("--medui", required=True)
    parser.add_argument("--expected", default=str(HERE / "expected.json"))
    parser.add_argument("--update", action="store_true")
    parser.add_argument("--any-commit", action="store_true")
    parser.add_argument("--render", action="store_true",
                        help="also render the reference screen with both projects and compare the "
                             "frames and the evidence envelopes (needs a Vulkan device)")
    args = parser.parse_args(argv)
    if args.update and args.any_commit:
        parser.error("the record is only made from the pinned commits")
    if args.update and not args.render:
        parser.error("the record holds the rendered sections: --update needs --render")
    expected = Path(args.expected)
    try:
        recorded = json.loads(expected.read_text())
        observed = observe(args)
    # Anything that stops the run, expected or not, must not read as a comparison result.
    except Exception as error:
        print(f"CANNOT COMPARE: {type(error).__name__}: {error}")
        return 2
    if args.update:
        new = record.updated(recorded, observed)
        expected.write_text(record.dumps(new))
        print(f"wrote {expected}")
        problems = record.annotation_problems(new)
        for problem in problems:
            print(problem)
        return 1 if problems else 0
    # Without --render the two sections that need a Vulkan device are not observed, and say so.
    skipped = [] if args.render else sorted(RENDER_SECTIONS & set(recorded))
    if skipped:
        print(f"not compared, they need --render: {', '.join(skipped)}")
    problems = (record.compare({k: v for k, v in recorded.items() if k not in skipped}, observed)
                + record.annotation_problems(recorded))
    if not problems:
        print(f"results match the record: {sum(map(len, observed.values()))} probes")
        return 0
    print("\n".join(problems))
    print(f"\n{len(problems)} difference(s) from {expected.name}. A change that closes or adds a "
          "divergence updates the record in the same pull request: see "
          "docs/parity/interoperability-audit.md, 'The CI job'.")
    return 1


if __name__ == "__main__":
    sys.exit(main())
