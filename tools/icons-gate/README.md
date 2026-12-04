# Gate A: icon sharpness

Before the desktop app's icons move to Material Symbols for good, this checks
that the new renderer (`desktop/app/qml/components/Icon.qml`) is at least as
sharp as the old one at every size and scale it will draw.

It renders a matrix off screen, with Qt's own test runner, and measures every
cell:

- 12 icons (home, chat, apps, settings, clipboard, folder, notifications,
  phone, chevron, add, skip next, close) at 16, 20 and 24 px
- at 100, 125, 150, 175 and 200% display scale (`QT_SCALE_FACTOR`)
- on the light and the dark surface
- three ways: **a** today's scaled Shape stroking the Lucide path, **b** the
  new `Icon` (the variable font drawn natively), **c** hinted static
  instances of the font (opsz 20 and 24, FILL 0 and 1, through ttfautohint)

**b** passes a cell when:

- its edges are no softer than **a**'s: the share of half-covered pixels
  along the ink is at most 0.02 above today's;
- there's no colour fringe (sub-pixel smoothing would show one);
- its ink stays centred the same way at 16, 20 and 24 px (within a device
  pixel);
- FILL and GRAD visibly change it (more ink filled; less ink at GRAD -25 on
  the dark surface);
- the right-to-left flip of a pointing glyph is as sharp as the glyph.

If **b** fails on a system, **c** is the fallback there (its cells are in the
same report to compare), and after it a raster image provider.

## Running it

Needs Qt (its `qmltestrunner`), Python with fontTools, and for **c**
ttfautohint (`pip install "fonttools[woff]==4.68.0" ttfautohint-py`), and the
icon font from `cargo xtask icons`.

```
python tools/icons-gate/gate_a.py --qt-root C:/Qt/6.12.0/msvc2022_64
```

Results go to `target/icons-gate/<system>/`: the cells as PNGs,
`report.json` (every measurement and the failures) and `index.html` (every
cell at 4x, to look at). It exits with 1 if **b** fails a cell. `--scales
1,1.5` runs fewer scales.

On GitHub, the **Icons gate** workflow (started by hand) runs it on Windows,
Linux and macOS and uploads each system's results.
