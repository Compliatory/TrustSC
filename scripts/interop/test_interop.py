"""Tests of the comparison and of the guards that keep a probe from passing without running.

    python3 -I -m unittest discover -s scripts/interop      (or: python3 -I scripts/interop/test_interop.py)
"""

import contextlib
import io
import json
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE))
import record  # noqa: E402
import render  # noqa: E402
import run  # noqa: E402

AGREE = {"mdux": {"errors": [], "exit": 0}, "trustsc": {"errors": [], "exit": 0}}
DIFFER = {"mdux": {"errors": [], "exit": 0}, "trustsc": {"errors": ["MEDUI-E010@1:1"], "exit": 1}}


def one(result, issues, probe="probe/x"):
    return {"medui": {probe: {"issues": issues, "result": result}}}


class Compare(unittest.TestCase):
    def assert_one(self, messages, *parts):
        self.assertEqual(len(messages), 1, messages)
        for part in parts:
            self.assertIn(part, messages[0])

    def test_equal_results_pass(self):
        self.assertEqual(record.compare(one(DIFFER, [214]), {"medui": {"probe/x": DIFFER}}), [])

    def test_new_divergence_names_the_probe(self):
        self.assert_one(record.compare(one(AGREE, []), {"medui": {"probe/x": DIFFER}}),
                        "NEW DIVERGENCE", "medui / probe/x", "recorded as agreeing")

    def test_closed_divergence_names_the_probe_and_issue(self):
        self.assert_one(record.compare(one(DIFFER, [214]), {"medui": {"probe/x": AGREE}}),
                        "CLOSED DIVERGENCE", "medui / probe/x", "#214")

    def test_changed_divergence_names_the_issue(self):
        other = {"mdux": DIFFER["mdux"], "trustsc": {"errors": ["MEDUI-E012@1:1"], "exit": 1}}
        self.assert_one(record.compare(one(DIFFER, [214]), {"medui": {"probe/x": other}}),
                        "CHANGED RESULT", "#214")

    def test_missing_and_extra_probes(self):
        two = {"medui": {"probe/x": DIFFER, "probe/y": DIFFER}}
        self.assert_one(record.compare(one(DIFFER, [214]), two), "NEW DIVERGENCE", "probe/y")
        record_of_two = record.updated({}, two)
        self.assert_one(record.compare(record_of_two, {"medui": {"probe/x": DIFFER}}),
                        "PROBE DID NOT RUN", "probe/y")

    def test_empty_runs_never_pass(self):
        self.assert_one(record.compare(one(DIFFER, [214]), {}), "no probe of this section ran")
        self.assert_one(record.compare(one(DIFFER, [214]), {"medui": {}}), "no probe")
        self.assert_one(record.compare({}, {}), "empty")

    def test_types_are_not_conflated(self):
        was = {"contract": {"mdux committed grammar matches the tool": {"issues": [], "result": True}}}
        self.assert_one(record.compare(was, {"contract": {"mdux committed grammar matches the tool": 1}}),
                        "CHANGED RESULT")

    def test_divergence_must_name_an_issue(self):
        for issues in ([], None, ["214"], [0]):
            self.assertTrue(record.annotation_problems(one(DIFFER, issues)), issues)
        self.assertTrue(record.annotation_problems(one(AGREE, [214])))
        self.assertEqual(record.annotation_problems(one(DIFFER, [214])), [])

    def test_reference_divergences_are_read_from_the_result(self):
        same, other = {"mdux": [1], "trustsc": [1]}, {"mdux": [1], "trustsc": [2]}
        for probe, agrees, differs in (("node order", same, other),
                                       ("golden references", same, other),
                                       ("rectangles", {"differing": {}}, {"differing": {"a": 1}})):
            self.assertIs(record.diverges("reference", probe, agrees, {}), False, probe)
            self.assertIs(record.diverges("reference", probe, differs, {}), True, probe)

    def test_update_does_not_classify(self):
        new = record.updated(one(AGREE, []), {"medui": {"probe/x": DIFFER}})
        self.assertIsNone(new["medui"]["probe/x"]["issues"])
        self.assertTrue(record.annotation_problems(new))
        kept = record.updated(one(DIFFER, [214]), {"medui": {"probe/x": DIFFER}})
        self.assertEqual(kept["medui"]["probe/x"]["issues"], [214])


class CommittedRecord(unittest.TestCase):
    def test_every_divergence_names_an_issue(self):
        committed = json.loads((HERE / "expected.json").read_text())
        self.assertEqual(record.annotation_problems(committed), [])
        self.assertTrue(all(committed.values()) and len(committed) == 12)

    def test_the_workflow_uses_the_pins(self):
        pins = tomllib.loads((HERE / "pins.toml").read_text())
        workflow = (HERE.parent.parent / ".github/workflows/interop.yml").read_text()
        tools = pins["toolchain"]
        for value in (tools["image"], tools["cmake_version"], tools["cmake_sha256"], tools["rust"]):
            self.assertIn(value, workflow)
        # The rendered frames and envelopes need a Vulkan device in the job.
        self.assertIn("--render", workflow)
        self.assertIn("mesa-vulkan-drivers", workflow)
        for action in re.findall(r"uses:\s*(\S+)", workflow):
            self.assertRegex(action, r"@[0-9a-f]{40}$")
        # The manifest the build reads and the comparison names one contract commit.
        manifest = tomllib.loads((HERE.parent.parent / "medui-conformance.toml").read_text())
        self.assertEqual(manifest["commit"], pins["medui"]["commit"])
        # MduX's own pin may differ; it is documented, and the differences it causes are tracked.
        self.assertRegex(pins["mdux"]["own_medui_commit"], r"^[0-9a-f]{40}$")

    def test_a_mdux_pinning_another_contract_than_documented_is_refused(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        mdux = Path(directory.name)
        pins = {"mdux": {"own_medui_commit": "a" * 40}, "medui": {"commit": "b" * 40}}
        (mdux / "medui-conformance.toml").write_text(f'commit = "{"a" * 40}"\n')
        run.check_own_medui_pin(mdux, pins, False)
        (mdux / "medui-conformance.toml").write_text(f'commit = "{"c" * 40}"\n')
        with self.assertRaisesRegex(run.ProbeError, "documents"):
            run.check_own_medui_pin(mdux, pins, False)
        run.check_own_medui_pin(mdux, pins, True)


class ReferenceScreen(unittest.TestCase):
    """The proposed contribution holds what both projects actually bake."""

    ROOT = HERE.parent.parent
    PROPOSAL = ROOT / "docs/parity/reference-screen"

    def load(self, path):
        return tomllib.loads(path.read_text())

    def test_resources_are_the_ones_trustsc_embeds(self):
        for copy, original in (("resources/roboto", "assets/fonts/roboto"),
                               ("resources/logo", "assets/images/acme-logo")):
            for path in (self.ROOT / original).iterdir():
                self.assertEqual((self.PROPOSAL / copy / path.name).read_bytes(), path.read_bytes(),
                                 path.name)
        ppm = (self.PROPOSAL / "resources/logo/logo-acme-144x48.ppm").read_bytes()
        pixels = ppm.split(maxsplit=4)[4]
        qoi = (self.PROPOSAL / "resources/logo/logo-acme-144x48.qoi").read_bytes()
        # The QOI file holds one literal RGB chunk per pixel of the PPM.
        self.assertEqual(qoi[14:-8], b"".join(b"\xfe" + pixels[i:i + 3]
                                              for i in range(0, len(pixels), 3)))

    def test_mdux_recipes_say_what_trustsc_approves(self):
        fixture = self.load(self.ROOT / "tools/trustsc-font-baker/fixtures/roboto-demo.toml")
        font = self.load(self.PROPOSAL / "mdux/font.toml")
        self.assertEqual(font["locales"]["ids"], fixture["font"]["locales"])
        self.assertEqual(font["package"]["pixelSize"], fixture["font"]["pixel_height"])
        charset = font["charset"]
        self.assertEqual(list(zip(charset["names"], charset["firstCodePoints"],
                                  charset["lastCodePoints"])),
                         [(c["name"], c["first"], c["last"]) for c in fixture["charset"]])
        used = set(re.findall(r't\("([^"]+)"\)',
                              (self.PROPOSAL / "ReferenceScreen.medui").read_text()))
        for locale in font["locales"]["ids"]:
            strings = self.load(self.PROPOSAL / f"mdux/text-{locale.lower()}.toml")["strings"]
            approved = {a["id"]: a["value"] for a in fixture["approved_strings"]
                        if a["locale"] == locale}
            self.assertEqual(set(strings["keys"]), used, locale)
            self.assertEqual(strings["values"], [approved[k] for k in strings["keys"]], locale)


class ToolVersion(unittest.TestCase):
    """A report is compared without the version its tool names, and with every other byte."""

    MDUX = (b'{\n  "outputs": [{"path": "package.json", "sha256": "aa"}],\n  "tool": "mdux-textbake",\n'
            b'  "toolVersion": "%s"\n}\n')
    TRUSTSC = b'{\n  "toolchain_id": "trustsc-screen-baker-%s",\n  "package_sha256": "%s"\n}\n'

    def digest(self, text, name="report.json", recipes=()):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path = Path(directory.name) / name
        path.write_bytes(text)
        return run._output_digest(path, recipes)

    def test_the_version_does_not_count(self):
        self.assertEqual(self.digest(self.MDUX % b"0.8.0"), self.digest(self.MDUX % b"0.9.0"))
        self.assertEqual(self.digest(self.TRUSTSC % (b"0.8.0", b"aa")),
                         self.digest(self.TRUSTSC % (b"0.9.1", b"aa")))
        self.assertEqual(self.digest(self.TRUSTSC % (b"0.8.0-rc.1+b2", b"aa")),
                         self.digest(self.TRUSTSC % (b"0.8.0", b"aa")))

    def test_anything_else_does_count(self):
        self.assertNotEqual(self.digest(self.TRUSTSC % (b"0.8.0", b"aa")),
                            self.digest(self.TRUSTSC % (b"0.8.0", b"bb")))
        self.assertNotEqual(self.digest(self.MDUX % b"0.9.0"),
                            self.digest((self.MDUX % b"0.9.0").replace(b"mdux-textbake", b"mdux-other")))
        self.assertNotEqual(self.digest(self.TRUSTSC % (b"0.8.0", b"aa")),
                            self.digest((self.TRUSTSC % (b"0.8.0", b"aa")).replace(b"screen", b"font")))

    def test_other_toolchain_ids_count(self):
        recipe = b'toolchain_id = "rust-%s+locked"\n'
        self.assertNotEqual(self.digest(recipe % b"1.87.0", "report.json"),
                            self.digest(recipe % b"1.88.0", "report.json"))

    def test_only_reports(self):
        self.assertNotEqual(self.digest(self.MDUX % b"0.8.0", "package.json"),
                            self.digest(self.MDUX % b"0.9.0", "package.json"))

    def test_digest_of_a_recipe_that_names_the_version(self):
        def recipe(version):
            directory = tempfile.TemporaryDirectory()
            self.addCleanup(directory.cleanup)
            path = Path(directory.name) / "r.toml"
            path.write_bytes(b'toolchain_id = "trustsc-screen-baker-%s"\nscreen_id = "S"\n' % version)
            return path

        import hashlib
        reports = []
        for version in (b"0.8.0", b"0.9.0"):
            path = recipe(version)
            raw = hashlib.sha256(path.read_bytes()).hexdigest().encode()
            reports.append(self.digest(b'{"recipe": {"sha256": "%s"}}' % raw, recipes=[path]))
        self.assertEqual(reports[0], reports[1])
        other = recipe(b"0.8.0")
        other.write_bytes(other.read_bytes() + b'surface_width = 1\n')
        raw = hashlib.sha256(other.read_bytes()).hexdigest().encode()
        self.assertNotEqual(reports[0], self.digest(b'{"recipe": {"sha256": "%s"}}' % raw, recipes=[other]))


def png(width, height, pixels, colour=2, filter_type=0):
    """A PNG of `pixels` (rows of bytes); every row uses the one filter, which is applied here."""
    import struct
    import zlib

    channels = 3 if colour == 2 else 4
    stride = width * channels
    raw, previous = b"", bytes(stride)
    for y in range(height):
        row = bytes(pixels[y * stride:(y + 1) * stride])
        out = bytearray()
        for i, value in enumerate(row):
            left = row[i - channels] if i >= channels else 0
            up = previous[i]
            corner = previous[i - channels] if i >= channels else 0
            guess = {0: 0, 1: left, 2: up, 3: (left + up) // 2}.get(filter_type)
            if guess is None:  # Paeth
                p = left + up - corner
                guess = min((left, up, corner), key=lambda v: abs(p - v))
            out.append((value - guess) & 255)
        raw += bytes([filter_type]) + bytes(out)
        previous = row

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, colour, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


class Frames(unittest.TestCase):
    """What the rendered probes read from a frame."""

    PIXELS = bytes((x * 7 + y * 13 + c * 29) & 255 for y in range(5) for x in range(6) for c in range(3))

    def test_every_filter_is_undone(self):
        for filter_type in range(5):
            self.assertEqual(render.read_png(png(6, 5, self.PIXELS, filter_type=filter_type)),
                             (6, 5, self.PIXELS), filter_type)

    def test_an_opaque_rgba_frame_loses_its_alpha_and_a_translucent_one_is_refused(self):
        rgba = b"".join(self.PIXELS[i:i + 3] + b"\xff" for i in range(0, len(self.PIXELS), 3))
        self.assertEqual(render.read_png(png(6, 5, rgba, colour=6)), (6, 5, self.PIXELS))
        translucent = rgba[:3] + b"\x80" + rgba[4:]
        with self.assertRaisesRegex(ValueError, "not opaque"):
            render.read_png(png(6, 5, translucent, colour=6))

    def test_a_raster_may_start_with_whitespace_values(self):
        for first in (b"\n", b" ", b"\t", b"\x00"):
            raster = first + bytes(range(1, 12))
            self.assertEqual(render.read_ppm(b"P6\n2 2\n255\n" + raster), (2, 2, raster))
        with self.assertRaises(ValueError):
            render.read_ppm(b"P6\n2 2\n255\n" + bytes(11))

    def test_envelope_rows_are_sorted_by_locale_node_check(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path = Path(directory.name) / "e.json"
        row = lambda locale, node, check: {"identity": {"locale": locale, "node": node,
                                                        "check": {"id": check}}, "outcome": "pass"}
        path.write_text(json.dumps({"rows": [row("fr-FR", "b", "x"), row("en-US", "b", "y"),
                                             row("en-US", "a", "z")]}))
        self.assertEqual(render.envelope_rows(path), [["en-US", "a", "z", "pass"],
                                                      ["en-US", "b", "y", "pass"],
                                                      ["fr-FR", "b", "x", "pass"]])

    def test_other_files_are_refused(self):
        with self.assertRaises(ValueError):
            render.read_png(b"P6 1 1 255 abc")
        with self.assertRaises(ValueError):
            render.read_ppm(b"P6 2 2 255 abc")

    def test_the_dominant_colour_ignores_a_few_pixels_and_a_rectangle_must_fit(self):
        frame = (4, 4, bytes([10, 20, 30] * 16))
        flat = bytearray(frame[2])
        flat[:3] = b"\xff\xff\xff"
        frame = (4, 4, bytes(flat))
        self.assertEqual(render.dominant(frame, (0, 0, 4, 4)), "#0a141e")
        self.assertEqual(render.corner(frame), "#ffffff")
        with self.assertRaisesRegex(ValueError, "outside"):
            render.dominant(frame, (2, 2, 4, 4))


class NewSections(unittest.TestCase):
    """Where the result itself says whether the projects differ: input, rendering, evidence."""

    def differs(self, section, probe, result):
        return record.diverges(section, probe, result, {})

    def test_a_press_that_misses_its_control_diverges(self):
        probe = "pointer press at the pixel mdux resolves for acknowledge"
        self.assertFalse(self.differs("input", probe, {"mdux": [1, 2], "trustsc": "button acknowledge"}))
        self.assertTrue(self.differs("input", probe, {"mdux": [1, 2], "trustsc": "none"}))
        self.assertTrue(self.differs("input", probe, {"mdux": [1, 2], "trustsc": "critical other"}))

    def test_keyboard_operation_is_a_divergence_only_while_mdux_lacks_it(self):
        probe = "keyboard operation of buttons"
        order = {"focus order": ["a"]}
        self.assertTrue(self.differs("input", probe, {"mdux": {"op": False}, "trustsc": order}))
        self.assertIsNone(self.differs("input", probe, {"mdux": {"op": True}, "trustsc": order}))

    def test_scenario_directives_are_compared_by_family(self):
        probe = "scenario input directives"

        def result(baked, kinds):
            return {"mdux": {d: "baked" for d in baked} | {"key Tab": "error"},
                    "trustsc": {"event kinds": kinds}}

        self.assertTrue(self.differs("input", probe, result(["pointer down a", "text A"],
                                                            ["ButtonPressed", "CharTyped"])))
        self.assertFalse(self.differs("input", probe, result(["pointer down a", "key Commit"],
                                                             ["PointerDown", "KeyDown"])))
        # Each side supports some input, but not the same: still a difference.
        self.assertTrue(self.differs("input", probe, result(["pointer down a"], ["KeyDown"])))

    def test_frames_and_envelopes(self):
        self.assertTrue(self.differs("rendered", "x", {"mdux": "#000000", "trustsc": "#ffffff"}))
        self.assertFalse(self.differs("rendered", "x", {"mdux": [1, 2], "trustsc": [1, 2]}))
        row = ["en-US", "a", "extent-equality", "pass"]
        self.assertTrue(self.differs("evidence", "envelope rows",
                                     {"mdux": {"rows": [row]}, "trustsc": {"rows": []}}))
        # The same number of rows is not agreement when they are other rows.
        self.assertTrue(self.differs("evidence", "envelope rows",
                                     {"mdux": {"rows": [row]}, "trustsc": {"rows": [["en-US", "b", *row[2:]]]}}))
        self.assertFalse(self.differs("evidence", "envelope rows",
                                      {"mdux": {"rows": [row]}, "trustsc": {"rows": [row]}}))


class RenderFlag(unittest.TestCase):
    """The sections that need a Vulkan device are compared only when they were observed."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name).resolve()
        self.expected = self.dir / "expected.json"
        self.expected.write_text(record.dumps({**one(DIFFER, [214]), "rendered": {
            "frame size": {"issues": [], "result": {"mdux": [1, 1], "trustsc": [1, 1]}}}}))

    def main(self, observed, *flags):
        argv = ["--mdux-source", ".", "--mdux-build", ".", "--medui", ".",
                "--expected", str(self.expected), *flags]
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            status = run.main(argv, observe=lambda _: observed)
        return status, out.getvalue()

    def test_without_the_flag_the_rendered_sections_are_skipped_and_said_so(self):
        status, text = self.main({"medui": {"probe/x": DIFFER}})
        self.assertEqual(status, 0)
        self.assertIn("not compared, they need --render: rendered", text)

    def test_with_the_flag_a_missing_section_fails(self):
        status, text = self.main({"medui": {"probe/x": DIFFER}}, "--render")
        self.assertEqual(status, 1)
        self.assertIn("rendered: no probe of this section ran", text)

    def test_a_missing_ordinary_section_fails_even_without_the_flag(self):
        self.assertEqual(self.main({"rendered": {}})[0], 1)

    def test_update_needs_the_flag(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.main({"medui": {"probe/x": DIFFER}}, "--update")


class CannotRun(unittest.TestCase):
    """A probe that cannot run fails; it never produces a result to compare."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name).resolve()
        args = SimpleNamespace(mdux_source=self.dir, mdux_build=self.dir / "build", medui=self.dir)
        self.run_ = run.Run(args, self.dir / "work")

    def tool(self, body):
        path = self.dir / "tool"
        path.write_text("#!/bin/sh\n" + body)
        path.chmod(0o755)
        return path

    def refuses(self, call, part):
        with self.assertRaisesRegex(run.ProbeError, part):
            call()

    def test_missing_tool(self):
        self.refuses(lambda: self.run_.outcome([self.dir / "absent"], self.dir), "cannot run")

    def test_silent_tool(self):
        for body in ("exit 0\n", "exit 1\n"):
            self.refuses(lambda: self.run_.outcome([self.tool(body)], self.dir), "printed nothing")

    def test_crashing_tool(self):
        for body in ("echo x; exit 101\n", "echo x; exit 127\n", "echo x; kill -SEGV $$\n"):
            self.refuses(lambda: self.run_.outcome([self.tool(body)], self.dir), "crashed")

    def test_success_without_output_files(self):
        out = self.dir / "out"
        out.mkdir()
        self.refuses(lambda: self.run_.outcome([self.tool("echo ok\n")], self.dir, [out]),
                     "wrote nothing")

    def test_checker_without_findings(self):
        self.refuses(lambda: self.run_.check([self.tool("echo usage; exit 2\n")]), "no JSON findings")
        self.refuses(lambda: self.run_.check([self.tool("echo '{\"findings\": []}'; exit 1\n")]),
                     "contradicts")

    def test_build_directory_of_something_else(self):
        self.refuses(lambda: run.build_tools(self.dir, self.dir), "is not a build of")

    def test_build_failure(self):
        (self.dir / "CMakeCache.txt").write_text(f"CMAKE_HOME_DIRECTORY:INTERNAL={self.dir}\n")
        failed = subprocess.CompletedProcess([], 2, "ninja: build stopped", "")
        with mock.patch.object(run.subprocess, "run", return_value=failed):
            self.refuses(lambda: run.build_tools(self.dir, self.dir), "build failed")

    def main(self, observe):
        expected = self.dir / "expected.json"
        expected.write_text(record.dumps(one(DIFFER, [214])))
        argv = ["--mdux-source", ".", "--mdux-build", ".", "--medui", ".", "--expected", str(expected)]
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            status = run.main(argv, observe=observe)
        return status, out.getvalue()

    def test_exit_status(self):
        def broken(_):
            raise run.ProbeError("cannot run `mdux-meduic`")

        def surprise(_):
            raise KeyError("nodes")

        self.assertEqual(self.main(lambda _: {"medui": {"probe/x": DIFFER}})[0], 0)
        status, text = self.main(lambda _: {"medui": {"probe/x": AGREE}})
        self.assertEqual(status, 1)
        self.assertIn("CLOSED DIVERGENCE  medui / probe/x (tracked by #214)", text)
        for observe in (broken, surprise):
            status, text = self.main(observe)
            self.assertEqual(status, 2)
            self.assertIn("CANNOT COMPARE", text)
        self.assertEqual(self.main(lambda _: {})[0], 1)


if __name__ == "__main__":
    unittest.main()
