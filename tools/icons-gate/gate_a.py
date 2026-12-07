# SPDX-License-Identifier: GPL-3.0-or-later
"""Gate A: is the new icon renderer at least as sharp as the old one?

Renders the matrix (12 icons x 16/20/24 px x 100-200% scale x light and dark)
with three candidates, off screen, and measures every cell:

  a  today's renderer: a scaled Shape stroking the Lucide path
  b  the new Icon: the variable Material Symbols font, drawn natively
  c  hinted static instances of the font (needs ttfautohint; skipped without)

and checks what tools/icons-gate/README.md lists. Writes PNGs, report.json and
an index.html contact sheet (4x crops) under --out, and exits 1 if b fails any
cell. Needs Qt's qmltestrunner, and fontTools (with ttfautohint-py or the
ttfautohint program for candidate c).

    python tools/icons-gate/gate_a.py --qt-root C:/Qt/6.12.0/msvc2022_64
"""

import argparse
import json
import os
import platform
import shutil
import struct
import subprocess
import sys
import zlib
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
QML = REPO / "desktop/app/qml"
STUBS = REPO / "desktop/app/tests/qml/stubs"
SUBSET = REPO / "assets/icons/MaterialSymbolsRounded-NL.ttf"
GATE_QML = Path(__file__).resolve().parent / "tst_gate_a.qml"
SINGLETONS = ["Theme", "Tokens", "Icons", "StrokeIcons", "Links"]
SCALES = [1.0, 1.25, 1.5, 1.75, 2.0]
THEMES = {"light": ((0xFE, 0xF7, 0xFF), (0x1D, 0x1B, 0x20)), "dark": ((0x14, 0x12, 0x18), (0xE6, 0xE0, 0xE9))}

# Pass thresholds.
SOFTNESS_SLACK = 0.02  # b's share of half-covered edge pixels may exceed a's by this much
FRINGE_LIMIT = 24  # largest off-grey channel difference (0-255) before it's a colour fringe
CENTRE_SPREAD = 1.0  # device px the ink centre may wander across sizes
FILL_GAIN = 1.10  # filled ink / outlined ink, at least
GRADE_DROP = 0.995  # ink at GRAD -25 / ink at GRAD 0, at most (dark)


def find_runner(qt_root):
    names = ["qmltestrunner.exe", "qmltestrunner"] if os.name == "nt" else ["qmltestrunner"]
    roots = [Path(qt_root)] if qt_root else []
    if os.environ.get("QT_ROOT_DIR"):
        roots.append(Path(os.environ["QT_ROOT_DIR"]))
    for root in roots:
        for name in names:
            if (root / "bin" / name).is_file():
                return root / "bin" / name
    found = shutil.which("qmltestrunner")
    if found:
        return Path(found)
    sys.exit("qmltestrunner not found: pass --qt-root or set QT_ROOT_DIR")


def build_module(out):
    """The app's components and singletons, with the test stubs for the Rust
    ones, as the QML module app.nectarlink (as scripts/qml-tests.ps1 does)."""
    imports = out / "imports"
    module = imports / "app" / "nectarlink"
    if imports.exists():
        shutil.rmtree(imports)
    module.mkdir(parents=True)
    lines = ["module app.nectarlink"]
    for name in SINGLETONS:
        shutil.copy(QML / f"{name}.qml", module)
        lines.append(f"singleton {name} 1.0 {name}.qml")
    for stub in sorted(STUBS.glob("*.qml")):
        shutil.copy(stub, module)
        lines.append(f"singleton {stub.stem} 1.0 {stub.name}")
    for component in sorted((QML / "components").glob("*.qml")):
        shutil.copy(component, module)
        lines.append(f"{component.stem} 1.0 {component.name}")
    for item in sorted((STUBS / "items").glob("*.qml")):
        shutil.copy(item, module)
        lines.append(f"{item.stem} 1.0 {item.name}")
    lines.append("singleton GateConfig 1.0 GateConfig.qml")
    (module / "qmldir").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return imports, module


def make_statics(out):
    """Candidate c: static instances (opsz 20 and 24, FILL 0 and 1, wght 400,
    GRAD 0) hinted with ttfautohint. Empty if ttfautohint isn't available."""
    try:
        from fontTools.ttLib import TTFont
        from fontTools.varLib import instancer
    except ImportError:
        print("fontTools is missing: candidate c is skipped", file=sys.stderr)
        return []
    try:
        import ttfautohint as autohint_module
    except ImportError:
        autohint_module = None
    program = shutil.which("ttfautohint")
    if autohint_module is None and program is None:
        print("ttfautohint is missing (pip install ttfautohint-py): candidate c is skipped", file=sys.stderr)
        return []
    fonts = out / "fonts"
    fonts.mkdir(parents=True, exist_ok=True)
    statics = []
    for opsz in (20, 24):
        for fill in (0, 1):
            family = f"NL Gate Static {opsz} {fill}"
            plain = fonts / f"static-{opsz}-{fill}.ttf"
            hinted = fonts / f"static-{opsz}-{fill}-hinted.ttf"
            font = instancer.instantiateVariableFont(
                TTFont(SUBSET), {"FILL": fill, "GRAD": 0, "opsz": opsz, "wght": 400}
            )
            for record in font["name"].names:
                if record.nameID in (1, 16, 21):
                    record.string = family
                elif record.nameID == 4:
                    record.string = f"{family} Regular"
                elif record.nameID == 6:
                    record.string = family.replace(" ", "") + "-Regular"
            font.save(plain)
            if autohint_module is not None:
                autohint_module.ttfautohint(in_file=str(plain), out_file=str(hinted), no_info=True)
            else:
                subprocess.run([program, "--no-info", str(plain), str(hinted)], check=True)
            statics.append({"opsz": opsz, "fill": fill, "family": family, "url": hinted.resolve().as_uri()})
    return statics


def write_config(module, cells, statics):
    statics_qml = ", ".join(
        "{ opsz: %d, fill: %d, family: %s, url: %s }"
        % (s["opsz"], s["fill"], json.dumps(s["family"]), json.dumps(s["url"]))
        for s in statics
    )
    (module / "GateConfig.qml").write_text(
        "pragma Singleton\nimport QtQuick\n\nQtObject {\n"
        f"    readonly property string outDir: {json.dumps(str(cells.resolve()).replace(os.sep, '/'))}\n"
        f"    readonly property url subset: {json.dumps(SUBSET.resolve().as_uri())}\n"
        f"    readonly property var statics: [{statics_qml}]\n"
        "}\n",
        encoding="utf-8",
    )


def render(runner, imports, module, out, scale, statics):
    cells = out / "cells" / f"{int(round(scale * 100))}"
    if cells.exists():
        shutil.rmtree(cells)
    cells.mkdir(parents=True)
    write_config(module, cells, statics)
    env = dict(os.environ)
    env.update({"QT_SCALE_FACTOR": str(scale), "QT_QPA_PLATFORM": "offscreen", "QT_ENABLE_HIGHDPI_SCALING": "1"})
    env["PATH"] = str(runner.parent) + os.pathsep + env.get("PATH", "")
    result = subprocess.run(
        [str(runner), "-platform", "offscreen", "-import", str(imports), "-input", str(GATE_QML), "-o", "-,txt"],
        env=env,
    )
    if result.returncode != 0:
        sys.exit(f"rendering at {scale:g}x failed")
    return cells


def read_png(path):
    """8-bit RGB or RGBA PNG (what Qt writes) as rows of (r, g, b) tuples."""
    data = path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", path
    at, idat, width, height, channels = 8, b"", 0, 0, 0
    while at < len(data):
        (length,) = struct.unpack(">I", data[at : at + 4])
        kind = data[at + 4 : at + 8]
        body = data[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or interlace or colour not in (2, 6):
                raise ValueError(f"{path}: unsupported PNG (depth {depth}, colour {colour})")
            channels = 4 if colour == 6 else 3
        elif kind == b"IDAT":
            idat += body
        at += 12 + length
    raw = zlib.decompress(idat)
    stride = width * channels
    rows, prev = [], bytearray(stride)
    for y in range(height):
        kind = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1 : (y + 1) * (stride + 1)])
        for i in range(stride):
            left = line[i - channels] if i >= channels else 0
            up = prev[i]
            corner = prev[i - channels] if i >= channels else 0
            if kind == 1:
                line[i] = (line[i] + left) & 0xFF
            elif kind == 2:
                line[i] = (line[i] + up) & 0xFF
            elif kind == 3:
                line[i] = (line[i] + (left + up) // 2) & 0xFF
            elif kind == 4:
                p = left + up - corner
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - corner)
                pred = left if pa <= pb and pa <= pc else (up if pb <= pc else corner)
                line[i] = (line[i] + pred) & 0xFF
        rows.append([tuple(line[x * channels : x * channels + 3]) for x in range(width)])
        prev = line
    return rows


def measure(path, theme):
    """Coverage of each pixel between the surface and ink colours, and what
    it says about the cell."""
    bg, ink = THEMES[theme]
    span = [i - b for i, b in zip(ink, bg)]
    norm = sum(s * s for s in span)
    rows = read_png(path)
    partial = solid = 0
    total = 0.0
    fringe = 0
    xs, ys = [], []
    for y, row in enumerate(rows):
        for x, px in enumerate(row):
            c = sum((p - b) * s for p, b, s in zip(px, bg, span)) / norm
            c = min(1.0, max(0.0, c))
            total += c
            expected = [b + c * s for b, s in zip(bg, span)]
            fringe = max(fringe, int(max(abs(p - e) for p, e in zip(px, expected))))
            if c >= 0.9:
                solid += 1
            elif c > 0.1:
                partial += 1
            if c > 0.5:
                xs.append(x)
                ys.append(y)
    h, w = len(rows), len(rows[0])
    centre = ((min(xs) + max(xs) + 1) / 2 - w / 2, (min(ys) + max(ys) + 1) / 2 - h / 2) if xs else (0.0, 0.0)
    return {
        "softness": partial / max(1, partial + solid),
        "ink": total,
        "fringe": fringe,
        "centre": centre,
        "size": [w, h],
    }


def evaluate(out, scales):
    results, failures = {}, []
    for scale in scales:
        cells = out / "cells" / f"{int(round(scale * 100))}"
        for png in sorted(cells.glob("*.png")):
            results[f"{int(round(scale * 100))}/{png.stem}"] = measure(png, png.stem.split("-")[0])

    def get(scale, theme, candidate, icon, size):
        return results.get(f"{int(round(scale * 100))}/{theme}-{candidate}-{icon}-{size}")

    icons = sorted({key.split("-")[2] for key in results if key.split("/")[1].split("-")[1] == "b"})
    for scale in scales:
        for theme in THEMES:
            for icon in icons:
                centres = []
                for size in (16, 20, 24):
                    a, b = get(scale, theme, "a", icon, size), get(scale, theme, "b", icon, size)
                    cell = f"{int(round(scale * 100))}% {theme} {icon} {size}"
                    if not (a and b):
                        failures.append(f"{cell}: not rendered")
                        continue
                    if b["softness"] > a["softness"] + SOFTNESS_SLACK:
                        failures.append(f"{cell}: softer than today ({b['softness']:.3f} vs {a['softness']:.3f})")
                    if b["fringe"] > FRINGE_LIMIT:
                        failures.append(f"{cell}: colour fringe ({b['fringe']})")
                    centres.append(b["centre"])
                    filled = get(scale, theme, "bfill", icon, size)
                    if filled and icon not in ("plus", "close", "chevronRight") and filled["ink"] < b["ink"] * FILL_GAIN:
                        failures.append(f"{cell}: FILL doesn't show ({filled['ink']:.0f} vs {b['ink']:.0f})")
                    grade0 = get(scale, theme, "bgrade0", icon, size)
                    if theme == "dark" and grade0 and b["ink"] > grade0["ink"] * GRADE_DROP:
                        failures.append(f"{cell}: GRAD -25 doesn't show ({b['ink']:.0f} vs {grade0['ink']:.0f})")
                    rtl = get(scale, theme, "brtl", icon, size)
                    if rtl and rtl["softness"] > b["softness"] + SOFTNESS_SLACK:
                        failures.append(f"{cell}: softer when mirrored ({rtl['softness']:.3f})")
                if centres:
                    for axis in (0, 1):
                        values = [c[axis] for c in centres]
                        if max(values) - min(values) > CENTRE_SPREAD:
                            failures.append(
                                f"{int(round(scale * 100))}% {theme} {icon}: centring moves across sizes {values}"
                            )
    return results, failures


def contact_sheet(out, results, scales, failures):
    rows = []
    for scale in scales:
        pct = int(round(scale * 100))
        for theme in THEMES:
            cells = sorted(p for p in (out / "cells" / str(pct)).glob(f"{theme}-*.png"))
            imgs = "".join(
                f'<figure><img src="cells/{pct}/{p.name}" title="{p.stem}"><figcaption>{p.stem}</figcaption></figure>'
                for p in cells
            )
            rows.append(f"<h2>{pct}% · {theme}</h2><div class=row>{imgs}</div>")
    fails = "".join(f"<li>{f}</li>" for f in failures) or "<li>none</li>"
    html = (
        "<!doctype html><meta charset=utf-8><title>Gate A</title><style>"
        "body{font:13px system-ui;margin:16px;background:#fafafa;color:#222}"
        ".row{display:flex;flex-wrap:wrap;gap:8px}figure{margin:0}"
        "img{zoom:4;image-rendering:pixelated;image-rendering:crisp-edges}"
        "figcaption{font-size:10px;max-width:130px;overflow-wrap:anywhere}</style>"
        f"<h1>Gate A · {platform.system()}</h1><p>Failures:</p><ul>{fails}</ul>{''.join(rows)}"
    )
    (out / "index.html").write_text(html, encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--qt-root", help="Qt's folder (the one with bin/qmltestrunner)")
    parser.add_argument("--out", default=str(REPO / "target" / "icons-gate"), help="where the results go")
    parser.add_argument("--scales", default=",".join(f"{s:g}" for s in SCALES), help="display scales, e.g. 1,1.5")
    args = parser.parse_args()
    if not SUBSET.is_file():
        sys.exit(f"{SUBSET} is missing: run `cargo xtask icons` first")
    out = Path(args.out) / platform.system().lower()
    out.mkdir(parents=True, exist_ok=True)
    scales = [float(s) for s in args.scales.split(",")]
    runner = find_runner(args.qt_root)
    imports, module = build_module(out)
    statics = make_statics(out)
    for scale in scales:
        render(runner, imports, module, out, scale, statics)
    results, failures = evaluate(out, scales)
    (out / "report.json").write_text(
        json.dumps({"platform": platform.platform(), "candidate_c": bool(statics), "failures": failures,
                    "cells": results}, indent=1),
        encoding="utf-8",
    )
    contact_sheet(out, results, scales, failures)
    print(f"{len(results)} cells measured; report in {out}")
    for failure in failures:
        print("FAIL", failure)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
