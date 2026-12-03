# Icons

The desktop app's icon font: Material Symbols Rounded by Google, cut down to
the glyphs the app uses. Apache License 2.0 (`LICENSE-Apache-2.0.txt`, packaged
with the app's notices).

| File | What |
|---|---|
| `MaterialSymbolsRounded-NL.ttf` | The subset, family `Material Symbols Rounded NL`: FILL 0 to 1, GRAD -25 to 0, opsz 20 to 40, wght 200 to 400 |
| `MaterialSymbolsRounded-NL.txt` | What it was cut from (source hash, fontTools version, axes, code points) and its own hash |

Both are written by `cargo xtask icons` from `docs/design/icons.json` and the
font vendored in `third_party/material-symbols`; don't edit them by hand. To
add an icon, add a line to `icons.json` (`"name": "material_glyph_name"`), run
`cargo xtask icons` and use `Icons.name` in QML. CI runs
`cargo xtask icons --check`.

The desktop app compiles the font into its resources (`desktop/app/build.rs`).
