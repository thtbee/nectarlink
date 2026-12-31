# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Cuts assets/fonts/VazirmatnNL.ttf, the apps' Arabic and Persian letters, from Vazirmatn.

    python tools/xtask/subset_vazirmatn.py --source "Vazirmatn[wght].ttf"

The source is the file assets/fonts/README.md names; any other is refused. The
cut keeps only Arabic-script characters, so Latin letters and digits stay in
the app's own font, and only the weights the apps use. It gets a family name of
its own, so a Vazirmatn installed on the PC can't stand in for it (nor the
other way round), and Figtree's line metrics, so a line with Arabic in it is
as tall as one without and its text sits on the same line.

Writes the same bytes on every run with the same fontTools version.
"""

import argparse
import hashlib
import pathlib
import sys

FONTTOOLS = "4.68.0"
SOURCE_SHA256 = "696249a2c74b39ffdef55de4df2809c5b639d3ff80d618d8160a095d2fd49dca"
FAMILY = "Vazirmatn NL"
FONTS = pathlib.Path(__file__).resolve().parents[2] / "assets/fonts"
WEIGHTS = (400, 700)
# The Arabic blocks, the joiners and marks for the direction of text, and the
# space, which some systems expect in every font.
KEPT = [
    (0x0020, 0x0020),
    (0x0600, 0x06FF),
    (0x0750, 0x077F),
    (0x0870, 0x08FF),
    (0x200C, 0x200F),
    (0xFB50, 0xFDFF),
    (0xFE70, 0xFEFC),
]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", required=True, type=pathlib.Path)
    parser.add_argument("--output", type=pathlib.Path, default=FONTS / "VazirmatnNL.ttf")
    args = parser.parse_args()

    import fontTools
    from fontTools import subset
    from fontTools.ttLib import TTFont
    from fontTools.varLib import instancer

    if fontTools.version != FONTTOOLS:
        print(f"needs fonttools=={FONTTOOLS}, this is {fontTools.version}", file=sys.stderr)
        return 2
    if hashlib.sha256(args.source.read_bytes()).hexdigest() != SOURCE_SHA256:
        print("not the Vazirmatn that assets/fonts/README.md names", file=sys.stderr)
        return 2

    font = TTFont(args.source, recalcTimestamp=False)
    options = subset.Options()
    # The defaults join and place the letters; tnum keeps counting digits still.
    options.layout_features += ["tnum"]
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.recalc_timestamp = False
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=[c for first, last in KEPT for c in range(first, last + 1)])
    subsetter.subset(font)
    font = instancer.instantiateVariableFont(font, {"wght": WEIGHTS}, inplace=False)

    like = TTFont(FONTS / "Figtree.ttf")
    scale = font["head"].unitsPerEm / like["head"].unitsPerEm
    ascent = round(like["hhea"].ascent * scale)
    descent = round(like["hhea"].descent * scale)
    font["hhea"].ascent, font["hhea"].descent, font["hhea"].lineGap = ascent, descent, 0
    os2 = font["OS/2"]
    os2.sTypoAscender, os2.sTypoDescender, os2.sTypoLineGap = ascent, descent, 0

    postscript = FAMILY.replace(" ", "")
    names = {1: FAMILY, 3: f"{postscript};NectarLink subset", 4: FAMILY, 6: f"{postscript}-Regular", 16: FAMILY, 25: postscript}
    for record in font["name"].names:
        if record.nameID in names:
            record.string = names[record.nameID]

    font.flavor = None
    font.recalcTimestamp = False
    font.save(args.output, reorderTables=True)
    print(f"{args.output}: {args.output.stat().st_size} bytes, {len(font.getBestCmap())} characters")
    return 0


if __name__ == "__main__":
    sys.exit(main())
