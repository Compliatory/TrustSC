#!/usr/bin/env python3
"""The common reference screen (docs/parity/reference-screen/) on both projects.

    python3 -I scripts/interop/reference.py --mdux-source DIR --mdux-build DIR --out DIR

bakes and renders it with the MduX tools and reports its obligations beside TrustSC's committed
generated/screens/ReferenceScreen/verification.json. It needs a Vulkan device (lavapipe was used)
and an MduX build directory of the commit in pins.toml; --out must not exist. run.py imports the
bake steps and the geometry comparison, which need no device.

Exit status: 0 MduX's rows are those of expected/mdux-rows.json; 1 they are not; 2 a step failed.
"""

import argparse
import collections
import json
import shutil
import subprocess
import sys
from pathlib import Path

TRUSTSC = Path(__file__).resolve().parent.parent.parent
PROPOSAL = TRUSTSC / "docs/parity/reference-screen"
SOURCE = PROPOSAL / "ReferenceScreen.medui"
SCREEN = "generated/screen/reference-screen"
LOCALES = ("en-us", "fr-fr", "vi-vn", "ru-ru")


def prepare(mdux_source, mdux_tracked, root):
    """Lay out an MduX artifact root in `root` and return the bake steps as (name, argv, output).

    argv[0] is a tool name. `mdux_tracked` are the files taken from the MduX checkout: the shader
    package its renderer loads and the manifest its evidence envelope names the contract from.
    """
    for path in (SOURCE, PROPOSAL / "mdux", PROPOSAL / "resources"):
        copy = shutil.copytree if path.is_dir() else shutil.copyfile
        copy(path, root / path.name)
    for path in mdux_tracked:
        target = root / path.relative_to(mdux_source)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
    steps = [("font", "mdux-textbake", "font", "generated/font/reference-font")]
    steps += [(f"text {l}", "mdux-textbake", f"text-{l}", f"generated/text/reference-{l}")
              for l in LOCALES]
    steps += [("image", "mdux-imagebake", "image", "generated/image/LOGO-ACME"),
              ("screen", "mdux-meduic", "screen", SCREEN)]
    return [(name, [tool, "bake", f"mdux/{recipe}.toml", out], root / out)
            for name, tool, recipe, out in steps]


def rectangles(document):
    return {n["id"]: [n["bounds"][k] for k in ("x", "y", "width", "height")]
            for n in document["nodes"]}


def goldens(references):
    return {g["nodeId"]: {"bounds": [g["bounds"][k] for k in ("x", "y", "width", "height")],
                          "colorToken": g["colorToken"], "cvChecks": g["cvChecks"],
                          "textKey": g.get("textKey")} for g in references}


def geometry(root, trustsc_ir):
    """What the two compilers solved for the one source, and whether it is the expected layout."""
    theirs = json.loads((root / SCREEN / "package.json").read_text())
    their_goldens = json.loads((root / SCREEN / "goldens.json").read_text())
    expected = json.loads((PROPOSAL / "expected/layout.json").read_text())
    a, b = rectangles(theirs), rectangles(trustsc_ir)
    ga, gb = goldens(their_goldens), goldens(trustsc_ir["goldenReferences"])
    if not a or not b or not ga or not gb:
        raise ValueError("the reference screen comparison solved no node or no golden reference")
    return {
        "rectangles": {"nodes": {"mdux": len(a), "trustsc": len(b)},
                       "differing": {k: {"mdux": a.get(k), "trustsc": b.get(k)}
                                     for k in sorted(set(a) | set(b)) if a.get(k) != b.get(k)}},
        "node order": {"mdux": list(a), "trustsc": list(b)},
        "golden references": {"mdux": ga, "trustsc": gb},
        "equals expected/layout.json": {
            "mdux": a == expected["nodes"] and ga == expected["goldens"],
            "trustsc": b == expected["nodes"] and gb == expected["goldens"]},
    }


def table(outcomes):
    """(node, check, observation profile, candidate shared check) -> findings across the locales."""
    rows = collections.defaultdict(collections.Counter)
    for o in outcomes:
        shared = o.get("candidateProfile", {}).get("check", {}).get("id", "-")
        key = (o["nodeId"], o["check"], o["observationProfile"]["id"], shared)
        rows[key][o["finding"]] += 1
    return {key: dict(counts) for key, counts in sorted(rows.items())}


def render(args):
    mdux = Path(args.mdux_source).resolve()
    tools = Path(args.mdux_build).resolve() / "tools"
    root = Path(args.out).resolve()
    root.mkdir(parents=True)

    def run(argv, cwd=root):
        subprocess.run([str(a) for a in argv], cwd=cwd, check=True)

    run(["cmake", "--build", tools.parent, "--target", "mdux-textbake", "mdux-imagebake",
         "mdux-meduic", "mdux-verify-bake", "mdux-verify-ui"], TRUSTSC)
    tracked = [*sorted((mdux / "generated/shader").rglob("*.*")), mdux / "medui-conformance.toml"]
    for _, argv, _ in prepare(mdux, tracked, root):
        run([tools / argv[0], *argv[1:]])
    run([tools / "mdux-verify-bake", "bake", "mdux/screen.toml", SCREEN])
    run([tools / "mdux-verify-ui", f"--screen={root / SCREEN}", "--locales=all",
         f"--medui-evidence-out={root / 'evidence'}", f"--frame-image-dir={root / 'frames'}"])

    ir = subprocess.run([str(TRUSTSC / "target/debug/trustsc-medui-check"), "--dump-ir", SOURCE],
                        check=True, capture_output=True, text=True).stdout
    print(json.dumps(geometry(root, json.loads(ir)), indent=1))
    for name, file in (("MduX", root / SCREEN / "verification.json"),
                       ("TrustSC", TRUSTSC / "generated/screens/ReferenceScreen/verification.json")):
        outcomes = json.loads(file.read_text())["outcomes"]
        print(f"\n{name}: {len(outcomes)} obligations")
        for key, counts in table(outcomes).items():
            print("  ", *key, counts)
    envelope = json.loads((root / "evidence/reference-screen.medui-evidence.json").read_text())
    rows = sorted([r["identity"]["locale"], r["identity"]["node"], r["identity"]["check"]["id"],
                   r["outcome"]] for r in envelope["rows"])
    print(f"\nMduX envelope: {len(rows)} rows in {root / 'evidence'}; TrustSC derives none")
    expected = json.loads((PROPOSAL / "expected/mdux-rows.json").read_text())["rows"]
    if rows != expected:
        print("MduX rows differ from expected/mdux-rows.json:", json.dumps(rows))
        return 1
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--mdux-source", required=True)
    parser.add_argument("--mdux-build", required=True)
    parser.add_argument("--out", required=True)
    try:
        return render(parser.parse_args(argv))
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"CANNOT RUN: {type(error).__name__}: {error}")
        return 2


if __name__ == "__main__":
    sys.exit(main())
