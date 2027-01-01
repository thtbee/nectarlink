# Design

Contents:

| Path | What it is |
|---|---|
| `tokens.json` | Single source of truth for colors (per theme and seed), type, spacing, shapes, elevation, motion and icon sizes. QML, Compose and SwiftUI themes are generated from it |
| `icons.json` | The icon set: each icon name the app uses, its Material Symbols Rounded glyph and, for the icons the desktop app had before that set, their stroke drawing, which it draws instead. `cargo xtask icons` cuts the desktop font and writes `Icons.qml` from it (`assets/icons/README.md`) |
| `themes/index.html` | Theme overview from October 2026, before Hive, Glass and Fluent: Home screens, color roles, typography, components |
| `mockups/index.html` | Core flows as drawn in October 2026; the apps have moved on: pairing, phone setup, Choose your power, notifications, messages, mirroring and app windows, Deck, Power settings |
| `assets/` | Shared preview stylesheet and helpers used by the mockups |

Open the HTML files in a browser and switch themes and Material You seeds at the top.

## Decision (2026-10-05)

- **Bloom** is the default theme: the "Bloom Expressive" direction (C), refined to be minimal,
  soothing and professional. Material You tonal color roles, seeded from the phone's wallpaper
  (Honey is the brand default seed). Light and dark.
- **Graphite** is a second, built-in theme, translated from the maintainer's Graphite project
  (github.com/thtbee/graphite): archival paper (`#F5F2EB`) and obsidian slate (`#0D0D0E`),
  ink-black controls, hairline rules, faint drafting grid and paper grain, monospace uppercase
  annotations, crop marks, Instrument Serif display type and a rare handwritten margin note.
  Monochrome by design (Material You off). Variants: Paper and Slate.
- On the phone Bloom has been the default since 0.1.8. It was Graphite before, so an app that
  was already in use, and whose look was never picked, keeps Graphite.
- Home-screen widgets take their colors from the same schemes (`widgetScheme`, `WidgetPalette`), before
  Glass and before Bloom's light surfaces are swapped: the widget is `surface`, its buttons
  `surfaceContainerHigh`. Every filled shape on them is an `ImageView`, because that's the only thing a
  widget can color before Android 12.
- On the phone, Bloom's light surfaces are swapped (2026-12-22): the page is `surfaceContainer`,
  cards are `surface` and tiles on them `secondaryContainer`, so each stands out from what it lies
  on. The main PC card on Home stays `primaryContainer`. In dark, cards are the lighter
  `surfaceContainer` on `surface`.
- Something that can't be used now is an `outlineVariant` line without a fill, never a stronger
  shape than what works.
- Graphite's capitals are for labels of up to three words. A longer label is mono in sentence case,
  and names people chose are never changed.
- Directions **A (Honey Glass)** and **B (Graphite Pro)** were rejected.

## Principles

- No traffic-light green: success, done and connected states use the theme's own color
  (Material You primary in Bloom, ink/chalk in Graphite).
- Calm first: neutral surfaces, color only where it carries meaning (state, primary action, the
  connected device).
- Bloom's light surfaces step page, card, tile (desktop `Theme.qml`): the page takes the deeper
  tone (`tonedSurface`), a card `surface`, a tile or tonal button on it `secondaryContainer`.
  Home on the PC is the exception: toned cards (`homeCardColor`) on the light page, with deeper
  tiles (`homeTileColor`), and the phone's card in its peach. So is Home on the phone, which also
  keeps Material's text sizes and its own corners (`HomeLook.kt`). A box straight on the page goes
  through `Theme.pageFill()`. Never a third filled box inside a tile.
- Graphite's mono capitals are for labels of up to three words: a section's name, a button, a
  chip. Sentences and captions are Figtree 12 in sentence case, and a name someone chose never
  changes case (`verbatim` on `Txt` and `Chip`).
- Desktop pages share one frame: `PageColumn` (22 px from the edge, 1040 px wide at most, never
  centered), `EmptyState` (icon, title, one line, one button) and `Sheet` (dims the whole window;
  long ones keep their buttons in `footer`). The button that can't be undone is `danger`, and
  Cancel is `text`.
- Windows' high contrast wins over the picked theme: its own colors only, a hairline round every
  card and button, no transparency.
- No sloppy decoration: every texture, shadow and annotation must survive a 9-hour workday.
- Graphite's art-site effects (smudge physics, gritty lettering, scroll sound) are *not* used in
  the app; only its visual language is.
- Both themes share the same components and layout; themes only change tokens.
- Fonts are bundled (SIL OFL): Figtree (UI), Instrument Serif (Graphite display),
  Space Mono (Graphite labels), Vazirmatn (Arabic and Persian letters; on the phone, with the app in one of those languages). No fonts from the web at runtime.
- The iPhone app sets its text in San Francisco, which has the letters of every language the app
  speaks, and keeps Instrument Serif and Space Mono for Graphite's titles and labels where they have
  every letter of the text. Its icons are SF Symbols, its bars and sheets Apple's own glass; cards stay
  opaque. The components and a gallery that shows them all are in `ios/Packages/NectarlinkDesign`.
- Icons sit at the sizes in `tokens.json` "icons" (12, 16, 18, 20, 24, 32, 40) and nothing
  between. On Android they are Material Symbols Rounded (Apache-2.0).
- On the desktop, the app keeps its own stroke icons (`icons.json` "strokes": SVG paths on a
  24×24 grid, a 1.8 stroke with round caps and joins), on Home and everywhere else. A selected
  or switched-on stroke icon shows it in its colour and what's around it (the rail's pill and
  a 1.05 grow, a lit chip or tile), never by filling. An icon added since 2026-12-04 without a
  stroke drawing is its Material Symbols Rounded glyph, filled when selected or on; draw a new
  icon in the stroke style and add it to "strokes" to keep the set as one. Settings keeps its
  own stroke icons (`StrokeIcons.qml`) for its rows. Brand marks stay vector paths.
