# Design

Contents:

| Path | What it is |
|---|---|
| `tokens.json` | Single source of truth for colors (per theme and seed), type, spacing, shapes, elevation, motion and icon sizes. QML and Compose themes are generated from it |
| `icons.json` | The icon set: each icon name the app uses and its Material Symbols Rounded glyph. `cargo xtask icons` cuts the desktop font and writes `Icons.qml` from it (`assets/icons/README.md`) |
| `themes/index.html` | Theme overview: Home screens, color roles, typography, components |
| `mockups/index.html` | Core flows: pairing, phone setup, Choose your power, notifications, messages, mirroring and app windows, Deck, Power settings |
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
- Directions **A (Honey Glass)** and **B (Graphite Pro)** were rejected.

## Principles

- No traffic-light green: success, done and connected states use the theme's own color
  (Material You primary in Bloom, ink/chalk in Graphite).
- Calm first: neutral surfaces, color only where it carries meaning (state, primary action, the
  connected device).
- No sloppy decoration: every texture, shadow and annotation must survive a 9-hour workday.
- Graphite's art-site effects (smudge physics, gritty lettering, scroll sound) are *not* used in
  the app; only its visual language is.
- Both themes share the same components and layout; themes only change tokens.
- Fonts are bundled (SIL OFL): Figtree (UI), Instrument Serif (Graphite display),
  Space Mono (Graphite labels), Caveat (Graphite margin notes). No fonts from the web at runtime.
- Icons are Material Symbols Rounded (Apache-2.0), one set on both apps, at the sizes in
  `tokens.json` "icons" (12, 16, 18, 20, 24, 32, 40) and nothing between. A selected or
  switched-on icon is the filled glyph, never a bigger one; transport controls are always
  filled. Settings keeps its own stroke icons until its reworked set lands. Brand marks stay
  vector paths.
