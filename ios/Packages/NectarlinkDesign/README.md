# NectarlinkDesign

How the iPhone app looks: Bloom and Graphite in light and dark, and the parts every screen is built from.

- `Tokens.swift` and `Fonts/` are generated: change `docs/design/tokens.json` or `assets/fonts`, then run
  `cargo xtask tokens`. CI fails when they're out of date.
- `.nlTheme(appearance)` at the root of a scene gives everything inside its colors. A view reads
  `@Environment(\.nlTheme)`; the components do it themselves.
- Bars, sheets, menus, search and segmented controls are Apple's own. Cards are opaque. Nothing is green for
  "connected".
- Words are looked up in the app's `Localizable.xcstrings` (`ios/Resources`).

`Gallery/` is a small app that shows every component, and a test that photographs each page in both looks,
light and dark, at the largest text size, right to left and with Increase Contrast on. The **iOS design**
workflow runs it and keeps the pictures (`design-pictures-ios27`, `design-pictures-ios26`). Changed a
component? Look at its pictures. With a Mac: `cd Gallery && xcodegen && open Gallery.xcodeproj`.
