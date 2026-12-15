# Material Symbols Rounded

The variable Material Symbols Rounded font by Google (Apache-2.0, see
`LICENSE`), unmodified, from
[google/material-design-icons](https://github.com/google/material-design-icons)
at commit `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7`:

| File here | Upstream | SHA-256 |
|---|---|---|
| `MaterialSymbolsRounded.woff2` | `variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].woff2` | `3a0c75876e6e161f9afc145472130c25f5490c9434c0d5217d8745d155aa6183` |
| `MaterialSymbolsRounded.codepoints` | `variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].codepoints` | `a7404d9e5a1b63f496cf05ace45d386075886b5a7f123fba9f29527cb6006fde` |
| `LICENSE` | `LICENSE` | `58d1e17ffe5109a7ae296caafcadfdbe6a7d176f0bc4ab01e12a689b0499d8bd` |

Nothing here ships as is. `cargo xtask icons` cuts the font down to the glyphs
listed in `docs/design/icons.json` (`assets/icons/MaterialSymbolsRounded-NL.ttf`,
about 150 KB) and writes the desktop app's `Icons.qml` from the code points.

## Updating

1. Download the three files above from a newer commit, keeping the names here.
2. Put the WOFF2's SHA-256 and the commit in `docs/design/icons.json`
   (`font.sha256`, `font.$note`) and in the table above.
3. Run `cargo xtask icons` (it needs Python with the fontTools version that
   `icons.json` names: `pip install "fonttools[woff]==<version>"`) and check
   the app: a glyph Google redrew looks different everywhere it's used.
