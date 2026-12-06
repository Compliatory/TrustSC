"""Rendered frames and evidence envelopes of the common reference screen, on both projects.

Needs a Vulkan device (lavapipe in CI), so `run.py` reaches it only with `--render`. What is
compared is what does not depend on a glyph rasteriser or on a driver's anti-aliasing: the size of
the frame, the colour that fills most of the rectangle of the two backed rows and of the two button
faces, the colour of the surface, and whether the logo's pixels are those of its source. Left out,
and observed by hand: glyphs and edges (rasteriser and driver), and what a bound widget shows (the
two verification harnesses feed different values: MduX paints a solid field for the NumericDisplay
and no clock or status text, TrustSC paints the digit, the time and the state). `reference.py`
prints the obligations of both projects.
"""

import hashlib
import json
import re
import struct
import zlib
from collections import Counter

from reference import PROPOSAL, SCREEN, table

# Nodes whose rectangle is one flat fill whatever the harness feeds: the backed rows and the
# faces of the two buttons.
FLAT = ("topbar-background", "patient-bar-background", "acknowledge", "critical-action")


def read_png(data):
    """(width, height, RGB bytes) of a non-interlaced 8-bit RGB or RGBA PNG; nothing else."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    position, idat, header = 8, [], None
    while position < len(data):
        length, kind = struct.unpack(">I4s", data[position:position + 8])
        body = data[position + 8:position + 8 + length]
        position += 12 + length
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat.append(body)
    if header is None:
        raise ValueError("a PNG without a header")
    width, height, depth, colour, _, _, interlace = header
    if depth != 8 or colour not in (2, 6) or interlace:
        raise ValueError(f"unsupported PNG (depth {depth}, colour type {colour}, interlace {interlace})")
    channels = 3 if colour == 2 else 4
    stride = width * channels
    raw = zlib.decompress(b"".join(idat))
    if len(raw) != height * (stride + 1):
        raise ValueError("a PNG whose data does not fit its header")
    rows, previous = [], bytearray(stride)
    for y in range(height):
        kind, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            left = line[i - channels] if i >= channels else 0
            up = previous[i]
            corner = previous[i - channels] if i >= channels else 0
            if kind == 1:
                line[i] = (line[i] + left) & 255
            elif kind == 2:
                line[i] = (line[i] + up) & 255
            elif kind == 3:
                line[i] = (line[i] + (left + up) // 2) & 255
            elif kind == 4:
                p = left + up - corner
                best = min((abs(p - left), 0, left), (abs(p - up), 1, up), (abs(p - corner), 2, corner))
                line[i] = (line[i] + best[2]) & 255
            elif kind != 0:
                raise ValueError(f"PNG filter {kind}")
        rows.append(line)
        previous = line
    if channels == 4:
        if any(row[3::4].count(255) != width for row in rows):
            raise ValueError("a frame that is not opaque")
        rows = [bytearray(b for i, b in enumerate(row) if i % 4 != 3) for row in rows]
    return width, height, b"".join(rows)


def read_ppm(data):
    """(width, height, RGB bytes) of a binary PPM (P6, maximum 255)."""
    # One whitespace byte follows the maximum; the raster may itself begin with whitespace values.
    header = re.match(rb"P6\s+(\d+)\s+(\d+)\s+255\s", data)
    if header is None:
        raise ValueError("not a plain P6 frame")
    width, height = int(header[1]), int(header[2])
    pixels = data[header.end():]
    if len(pixels) != width * height * 3:
        raise ValueError("not a plain P6 frame")
    return width, height, pixels


def _pixels(frame, x, y, width, height):
    w, h, rgb = frame
    if x < 0 or y < 0 or x + width > w or y + height > h:
        raise ValueError(f"the rectangle {[x, y, width, height]} is outside the {w}x{h} frame")
    return [rgb[(row * w + x) * 3:(row * w + x + width) * 3] for row in range(y, y + height)]


def dominant(frame, rect):
    """The colour of most pixels of the rectangle, as #rrggbb."""
    count = Counter()
    for line in _pixels(frame, *rect):
        count.update(line[i:i + 3] for i in range(0, len(line), 3))
    return "#" + count.most_common(1)[0][0].hex()


def region_digest(frame, rect):
    return hashlib.sha256(b"".join(_pixels(frame, *rect))).hexdigest()


def corner(frame):
    return "#" + frame[2][:3].hex()


def logo_equals_source(frame, rect, source):
    """Whether the rectangle holds the pixels of the source image, which is the same size."""
    width, height = rect[2], rect[3]
    if (source[0], source[1]) != (width, height):
        raise ValueError("the logo and its rectangle differ in size")
    return region_digest(frame, rect) == hashlib.sha256(source[2]).hexdigest()


def rendered(mdux_png, trustsc_ppm, logo_ppm):
    """The `rendered` section of the record for one locale's two frames."""
    ours, theirs = read_ppm(trustsc_ppm), read_png(mdux_png)
    source = read_ppm(logo_ppm)
    nodes = json.loads((PROPOSAL / "expected/layout.json").read_text())["nodes"]
    results = {"frame size": {"mdux": list(theirs[:2]), "trustsc": list(ours[:2])},
               "surface margin colour": {"mdux": corner(theirs), "trustsc": corner(ours)},
               "logo pixels equal the source image": {
                   "mdux": logo_equals_source(theirs, nodes["brand-mark"], source),
                   "trustsc": logo_equals_source(ours, nodes["brand-mark"], source)}}
    for node in FLAT:
        results[f"dominant colour of {node}"] = {"mdux": dominant(theirs, nodes[node]),
                                                 "trustsc": dominant(ours, nodes[node])}
    return results


def envelope_rows(path):
    """The rows of an evidence envelope as [locale, node, check, outcome], sorted."""
    document = json.loads(path.read_text())
    return sorted([r["identity"]["locale"], r["identity"]["node"], r["identity"]["check"]["id"],
                   r["outcome"]] for r in document["rows"])


def evidence(mdux_root, trustsc_output):
    """The `evidence` section: what each tool emits for the one source. `trustsc_output` holds the
    committed outcomes, what the tool said about the envelope and the envelope it wrote, if any."""
    rows = envelope_rows(mdux_root / "evidence/reference-screen.medui-evidence.json")
    theirs = trustsc_output["rows"]
    expected = json.loads((PROPOSAL / "expected/mdux-rows.json").read_text())["rows"]
    outcomes = {"mdux": json.loads((mdux_root / SCREEN / "verification.json").read_text())["outcomes"],
                "trustsc": trustsc_output["outcomes"]}
    mapped = {side: sorted({f"{o['nodeId']} {o['check']}" for o in found if "candidateProfile" in o})
              for side, found in outcomes.items()}
    sets = {side: sorted({o["observationProfile"]["id"] for o in found})
            for side, found in outcomes.items()}
    findings = {side: dict(sorted(Counter(o["finding"] for o in found).items()))
                for side, found in outcomes.items()}
    return {
        "envelope rows": {"mdux": {"count": len(rows), "equals expected/mdux-rows.json": rows == expected,
                                   "outcomes": dict(sorted(Counter(r[3] for r in rows).items())),
                                   "checks": sorted({r[2] for r in rows})},
                          "trustsc": {"count": len(theirs), "says": trustsc_output["envelope"],
                                      "outcomes": dict(sorted(Counter(r[3] for r in theirs).items())),
                                      "checks": sorted({r[2] for r in theirs})}},
        "obligations mapped to a shared rule": mapped,
        "observation profiles used": sets,
        "findings by outcome": {side: {"obligations": len(outcomes[side]), **findings[side]}
                                for side in outcomes},
        "obligation table": {side: [[*k, v] for k, v in table(found).items()]
                             for side, found in outcomes.items()},
    }
