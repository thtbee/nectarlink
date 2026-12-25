# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Cuts the desktop app's icon font from Material Symbols Rounded.

Run by `cargo xtask icons`, which passes every argument; not meant to be run
by hand. Keeps only the given code points and the given axis ranges, renames
the family so a copy of Material Symbols installed on the PC can't stand in
for it, and writes the same bytes on every run with the same fontTools
version (no timestamps).

Needs fontTools with WOFF2 support (`pip install "fonttools[woff]==<version>"`).
"""

import argparse
import sys


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True, help="the variable Material Symbols Rounded font")
    parser.add_argument("--output", required=True, help="the TTF to write")
    parser.add_argument("--family", required=True, help="the subset's family name")
    parser.add_argument("--fonttools", required=True, help="the fontTools version that must run")
    parser.add_argument("--axes", required=True, help="AXIS=min:max,... the axis ranges to keep")
    parser.add_argument("--codepoints", required=True, help="hex code points to keep, comma separated")
    args = parser.parse_args()

    try:
        import fontTools
        from fontTools import subset
        from fontTools.ttLib import TTFont
        from fontTools.varLib import instancer
    except ImportError:
        print(f'fontTools is missing: pip install "fonttools[woff]=={args.fonttools}"', file=sys.stderr)
        return 2
    if fontTools.version != args.fonttools:
        print(
            f"fontTools {fontTools.version} is installed, the subset is cut with {args.fonttools}: "
            f'pip install "fonttools[woff]=={args.fonttools}"',
            file=sys.stderr,
        )
        return 2

    codepoints = sorted({int(cp, 16) for cp in args.codepoints.split(",") if cp})
    axes = {}
    for item in args.axes.split(","):
        tag, span = item.split("=")
        low, high = (float(v) for v in span.split(":"))
        axes[tag] = (low, high)

    # recalcTimestamp=False keeps head.modified as the source has it, so the
    # output doesn't change from one run to the next.
    font = TTFont(args.source, recalcTimestamp=False)
    present = {axis.axisTag: (axis.minValue, axis.maxValue) for axis in font["fvar"].axes}
    for tag, (low, high) in axes.items():
        if tag not in present:
            print(f"the font has no {tag} axis", file=sys.stderr)
            return 1
        if low > high or low < present[tag][0] or high > present[tag][1]:
            print(f"{tag} {low}:{high} is outside the font's {present[tag][0]}:{present[tag][1]}", file=sys.stderr)
            return 1

    options = subset.Options()
    # Every layout feature: FILL and the other axes may swap glyphs through
    # feature variations, and the subset must keep them.
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.recalc_timestamp = False
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=codepoints)
    subsetter.subset(font)

    limits = {tag: span for tag, span in axes.items() if span != present[tag]}
    if limits:
        font = instancer.instantiateVariableFont(font, limits, inplace=False)

    rename(font, args.family)
    font.flavor = None
    font.recalcTimestamp = False
    font.save(args.output, reorderTables=True)

    missing = [cp for cp in codepoints if cp not in font.getBestCmap()]
    if missing:
        print("not in the font: " + ", ".join(f"{cp:04x}" for cp in missing), file=sys.stderr)
        return 1
    return 0


def rename(font, family: str) -> None:
    """Gives the subset its own family name, so Qt never picks a Material
    Symbols font installed on the PC in its place."""
    postscript = family.replace(" ", "")
    for record in font["name"].names:
        if record.nameID in (1, 16, 21):
            record.string = family
        elif record.nameID == 4:
            record.string = f"{family} Regular"
        elif record.nameID == 6:
            record.string = f"{postscript}-Regular"
        elif record.nameID == 3:
            record.string = f"{postscript}-Regular;NectarLink subset"
        elif record.nameID == 25:
            # The variations PostScript name prefix.
            record.string = postscript


if __name__ == "__main__":
    sys.exit(main())
