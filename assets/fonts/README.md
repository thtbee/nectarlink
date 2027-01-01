# Fonts

The typefaces both apps ship with, as named in `docs/design/tokens.json`.
All are under the [SIL Open Font License 1.1](https://openfontlicense.org);
each license sits next to its font and is packaged with it.

| File | Family | Used for |
|---|---|---|
| `Figtree.ttf` | Figtree (variable, weights 300 to 900) | All text in Bloom; body text in Graphite |
| `InstrumentSerif-Regular.ttf` | Instrument Serif | Graphite headings |
| `SpaceMono-Regular.ttf`, `SpaceMono-Bold.ttf` | Space Mono | Codes, IDs and Graphite labels |
| `VazirmatnNL.ttf` | Vazirmatn NL (variable, weights 400 to 700) | Arabic and Persian letters: on the PC in every language, on the phone with the app in one of those languages |

All but the last are taken unmodified from [google/fonts](https://github.com/google/fonts) at
commit `6e8069ff8ba3dab2a397fb30e7fbd243aba9b57a` (`ofl/figtree`,
`ofl/instrumentserif`, `ofl/spacemono`).

`VazirmatnNL.ttf` is cut from `ofl/vazirmatn/Vazirmatn[wght].ttf` there, at
commit `55cec97403f95d01f84fa905f31ffac533af17a5`, by
`tools/xtask/subset_vazirmatn.py`: only its Arabic-script characters, with
Figtree's line metrics and a name of its own. Latin letters stay in the fonts
above.

The desktop app compiles them into its resources (`desktop/app/build.rs`);
the Android app packages this folder as assets (`android/app/build.gradle.kts`).
