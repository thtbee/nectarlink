// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick
import app.nectarlink

// The active theme: Bloom (Material You, seed presets, the default), Hive
// (honey on charcoal or wax), Glass, Graphite (paper and slate), or Fluent
// (Windows 11's own look), light or dark, resolved from Preferences and the system. Colors
// come from Tokens (generated from docs/design/tokens.json); Material's
// "onX" roles are named "xContent" because QML reserves the "on" prefix.
QtObject {
    id: theme

    // Windows' high contrast theme, while one is on (else null). It replaces
    // the picked theme's colors with its own few, with Graphite's hairlines
    // round every card and button, no transparency and plain type.
    readonly property var contrast: Appearance.contrastColors !== "" ? JSON.parse(Appearance.contrastColors) : null
    readonly property var contrastPalette: contrast ? {
        primary: contrast.highlight, onPrimary: contrast.highlightText,
        primaryContainer: contrast.highlight, onPrimaryContainer: contrast.highlightText,
        secondaryContainer: contrast.window, onSecondaryContainer: contrast.text,
        surface: contrast.window, surfaceContainerLow: contrast.window, surfaceContainer: contrast.window,
        surfaceContainerHigh: contrast.window, surfaceContainerHighest: contrast.window,
        onSurface: contrast.text, onSurfaceVariant: contrast.text,
        outline: contrast.text, outlineVariant: contrast.text,
        success: contrast.text, warning: contrast.text, error: contrast.text, onError: contrast.window
    } : null
    readonly property bool hive: !contrast && Preferences.theme === "hive"
    readonly property bool graphite: contrast !== null || Preferences.theme === "graphite"
    // Graphite's own type: the serif headings and the mono capitals.
    readonly property bool graphiteType: graphite && !contrast
    readonly property bool glass: !contrast && (Preferences.theme === "glass" || Preferences.theme === "blurry")
    // Windows 11 (WinUI 3): Mica, layered cards, 4 px controls, the system accent.
    readonly property bool fluent: !contrast && Preferences.theme === "fluent"
    // Windows' accent ({ light, dark }), or null elsewhere: Fluent then uses its own blue.
    readonly property var systemAccent: Appearance.systemAccent !== ""
        ? JSON.parse(Appearance.systemAccent) : null
    readonly property bool dark: contrast ? contrast.dark
        : (Preferences.colorMode === "dark" || (Preferences.colorMode === "system" && Appearance.systemDark))
    // Bloom in light mode: the page takes the deeper tone and the cards the
    // light one, so a card, and a tile on it, stand out (see "Component colors").
    readonly property bool bloomLight: !hive && !graphite && !glass && !fluent && !dark
    readonly property bool amoled: !contrast && dark && Preferences.amoled && !fluent && !hive
        && (graphite || Preferences.seed === "black")
    // Hive dark with Pure black on: its own warm black ramp (tokens.json
    // "combBlack") rather than the cool one above, with hairlines in place
    // of glow.
    readonly property bool hiveAmoled: hive && dark && Preferences.amoled
    // Fades only, nothing moves. The one place that knows: the user's or the
    // system's choice, battery saver, no graphics card to draw with, or a
    // remote desktop, where every frame goes over the network.
    readonly property bool reduceMotion: Appearance.reduceMotion || Appearance.powerSaver
        || !pictures || Appearance.remoteSession
    // Whether something can be drawn as one picture (a layer): without a
    // graphics card that's black wherever nothing is in it.
    readonly property bool pictures: shaders && !softwareRendering
    // Whether the window asks Windows 11 for its backdrop. Glass is
    // translucent by design and always has its Acrylic, AMOLED included;
    // Fluent shows the one picked for it; Bloom and Graphite follow the Mica
    // switch unless pure black covers it; Hive keeps its own fixed colors.
    readonly property bool backdropWanted: !hive && !contrast
        && (glass || (fluent ? Preferences.fluentBackdrop !== "none" : (Preferences.backdrop && !amoled)))
    // The Mica switch in Settings: only for the themes it controls.
    readonly property bool micaSwitchShown: !hive && !glass && !fluent && !contrast

    // ---- Hive's comb ----
    readonly property var comb: Tokens.data.themes.hive.comb
    // Breathes and pulses: the user's setting, never with reduced motion or
    // battery saver (it holds still then).
    readonly property bool combMotion: hive && Preferences.combMotion && !reduceMotion
    // Windows draws without a graphics driver (the main window says so):
    // every animated frame then costs CPU, so the comb keeps still.
    property bool softwareRendering: false
    // The main window is being opened and can't be seen yet: what loads for it
    // is there when it can, without fading in.
    property bool opening: false
    // False where the processor draws (Linux and macOS, when the graphics
    // driver doesn't work): shaders, and layers with an effect, draw nothing
    // there, and take what they're put on with them.
    readonly property bool shaders: !Appearance.withoutCard
    // There, a Shape that's scrolled out of a list is drawn over what's
    // around the list (Qt takes "nothing of it shows" for "no limits"). Drawn
    // into a layer first, it's cut like any picture: on every Shape that can
    // be scrolled, or on what holds one that's scaled.
    readonly property bool shapeLayers: !shaders
    // Lighter on pure black, where the same lines read louder.
    readonly property color combLine: Qt.rgba(primary.r, primary.g, primary.b,
                                              hiveAmoled ? comb.lineAlphaAmoled
                                                         : (dark ? comb.lineAlphaDark : comb.lineAlphaLight))
    readonly property color combGlow: dark ? Qt.rgba(1.0, 0.62, 0.18, hiveAmoled ? comb.glowAlphaAmoled : comb.glowAlphaDark)
                                           : Qt.rgba(1.0, 0.72, 0.37, comb.glowAlphaLight)
    // One clock for every comb in the app (seconds), so two combs never draw
    // twice as often. The main window runs it while it's in front.
    property real combTime: 0
    property bool combClockRunning: false
    // The main window's comb has grown out of the logo in this run: opened
    // again from the tray, the window has it whole.
    property bool combGrown: false
    property double _combSince: 0
    property real _combBase: 0
    readonly property Timer _combClock: Timer {
        interval: theme.comb.frameMs
        repeat: true
        running: theme.combClockRunning && theme.combMotion
        onRunningChanged: {
            if (running)
                theme._combSince = Date.now()
            else
                theme._combBase = theme.combTime
        }
        onTriggered: theme.combTime = theme._combBase + (Date.now() - theme._combSince) / 1000
    }

    readonly property var bloomSeeds: Tokens.data.themes.bloom.seeds
    // Colors made from the desktop wallpaper (or null until they're known),
    // in the shape of a preset seed.
    readonly property var wallpaperSeed: Appearance.wallpaperColors !== ""
        ? JSON.parse(Appearance.wallpaperColors) : null
    // Material You color scheme extracted from the currently playing media artwork.
    readonly property var artworkSeed: {
        if (MediaList.activeColors === "")
            return null
        try {
            return JSON.parse(MediaList.activeColors)
        } catch (e) {
            return null
        }
    }
    readonly property bool isArtworkSeed: Preferences.seed === "artwork"
    readonly property bool ambientBlurActive: glass
    // Material You color schemes from paired phones (`[{ id, key, name, label, hasAccent, scheme }]`).
    readonly property var phoneSeeds: Appearance.phoneColors !== ""
        ? JSON.parse(Appearance.phoneColors) : []
    readonly property bool isPhoneSeed: Preferences.seed === "phone" || Preferences.seed.startsWith("phone:")
    readonly property var activePhoneSeed: {
        if (!isPhoneSeed)
            return null
        const targetId = Preferences.seed.startsWith("phone:") ? Preferences.seed.slice(6) : ""
        for (let i = 0; i < phoneSeeds.length; i++) {
            const p = phoneSeeds[i]
            if (targetId !== "" && p.id === targetId && p.scheme)
                return p.scheme
        }
        for (let i = 0; i < phoneSeeds.length; i++) {
            if (phoneSeeds[i].scheme)
                return phoneSeeds[i].scheme
        }
        return null
    }
    function phonePalette(deviceId) {
        for (let i = 0; i < phoneSeeds.length; i++) {
            const p = phoneSeeds[i]
            if ((deviceId === "" || p.id === deviceId) && p.scheme)
                return p.scheme[dark ? "dark" : "light"]
        }
        return null
    }
    // "artwork", "wallpaper", "phone" / "phone:<id>", or a preset name; dynamic
    // seeds fall back to wallpaper or the default preset until their colors are known.
    readonly property string seed: isArtworkSeed
        ? (artworkSeed ? "artwork" : (wallpaperSeed ? "wallpaper" : Tokens.data.themes.bloom.defaultSeed))
        : isPhoneSeed
          ? (activePhoneSeed ? Preferences.seed : (wallpaperSeed ? "wallpaper" : Tokens.data.themes.bloom.defaultSeed))
          : Preferences.seed === "wallpaper"
            ? (wallpaperSeed ? "wallpaper" : Tokens.data.themes.bloom.defaultSeed)
            : (bloomSeeds[Preferences.seed] ? Preferences.seed : Tokens.data.themes.bloom.defaultSeed)
    readonly property var seedColors: seed === "artwork"
        ? artworkSeed
        : (seed === "phone" || seed.startsWith("phone:"))
          ? activePhoneSeed
          : (seed === "wallpaper" ? wallpaperSeed : bloomSeeds[seed])
    readonly property var palette: contrast ? contrastPalette : hive
        ? Tokens.data.themes.hive.variants[dark ? (hiveAmoled ? "combBlack" : "comb") : "wax"]
        : (graphite
            ? Tokens.data.themes.graphite.variants[dark ? "slate" : "paper"]
            : (fluent
                ? Tokens.data.themes.fluent.variants[dark ? "dark" : "light"]
                : seedColors[dark ? "dark" : "light"]))
    // By the palette itself, which may be the last theme's for a moment.
    readonly property var status: palette.warning ? palette : Tokens.data.themes.bloom.status[dark ? "dark" : "light"]

    // ---- Color roles ----
    readonly property color primary: fluent && systemAccent ? systemAccent[dark ? "dark" : "light"] : palette.primary
    readonly property color primaryContent: palette.onPrimary
    // The accent as the dark variant draws it, for surfaces that stay dark
    // in light mode (the Island's pill): the light variant's deep accent
    // barely shows on near-black.
    readonly property var darkPalette: contrast ? contrastPalette : hive
        ? Tokens.data.themes.hive.variants.comb
        : (graphite
            ? Tokens.data.themes.graphite.variants.slate
            : (fluent ? Tokens.data.themes.fluent.variants.dark : seedColors.dark))
    readonly property color primaryOnDark: fluent && systemAccent ? systemAccent.dark : darkPalette.primary
    readonly property color primaryContentOnDark: darkPalette.onPrimary
    // Drawn on pictures and video, which stay dark in every theme: the fill
    // of a bar, its ink, and an error or a recording (primaryOnDark is on).
    readonly property color overlayFill: Qt.rgba(0, 0, 0, 0.68)
    readonly property color overlayInk: "#FFFFFF"
    readonly property color errorOnDark: darkPalette.error || Tokens.data.themes.bloom.status.dark.error
    // Fluent: a light wash of the accent, so it follows the system accent too.
    readonly property color primaryContainer: fluent
        ? Qt.tint(palette.surfaceContainer, Qt.rgba(primary.r, primary.g, primary.b, dark ? 0.18 : 0.12))
        : palette.primaryContainer
    readonly property color primaryContainerContent: fluent ? palette.onSurface : palette.onPrimaryContainer
    readonly property color secondaryContainer: palette.secondaryContainer
    readonly property color secondaryContainerContent: palette.onSecondaryContainer
    readonly property color surface: amoled ? "#000000" : palette.surface
    readonly property color surfaceLow: amoled ? "#050507" : palette.surfaceContainerLow
    readonly property color surfaceContainerLow: amoled ? "#050507" : palette.surfaceContainerLow
    readonly property color surfaceContainer: amoled ? "#0A0B0E" : palette.surfaceContainer
    readonly property color surfaceContainerHigh: amoled ? "#121318" : palette.surfaceContainerHigh
    readonly property color surfaceContainerHighest: amoled ? "#1A1C23" : palette.surfaceContainerHighest
    readonly property color surfaceContent: palette.onSurface
    readonly property color surfaceContentVariant: palette.onSurfaceVariant
    readonly property color outline: palette.outline
    readonly property color outlineVariant: amoled ? "#22242C" : palette.outlineVariant
    // Success never gets its own (green) color: it uses the theme's ink.
    readonly property color success: primary
    readonly property color warning: status.warning
    readonly property color error: status.error
    readonly property color errorContent: status.onError
    // A quiet error surface (the "sharing your screen" pill): the error hue
    // over the surface, with the surface's own ink so text stays readable.
    readonly property color errorContainer: Qt.tint(surfaceContainerHigh, Qt.rgba(error.r, error.g, error.b, dark ? 0.22 : 0.14))
    readonly property color errorContainerContent: surfaceContent

    // Menus sit above content. Keep the Glass tint over an opaque surface so
    // photos and the desktop wallpaper never bleed through the text.
    readonly property color menuSurface: glass ? Qt.tint(surfaceContainerHigh, cardColor) : surfaceContainerHigh

    // ---- Component colors (docs/design/assets/nl.css) ----
    // Hive: nearly opaque, so the comb shows through as texture without
    // ever crossing text.
    // Fluent: WinUI's card fill over the page layer (CardBackgroundFillColorDefault).
    readonly property color cardColor: fluent
        ? (dark ? Qt.rgba(1, 1, 1, 0.051) : Qt.rgba(1, 1, 1, 0.70))
        : hive
        ? (function() {
            const c = Qt.tint(surfaceContainer, Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b,
                                                        hiveAmoled ? 0.10 : (dark ? 0.12 : 0.18)))
            return Qt.rgba(c.r, c.g, c.b, hiveAmoled ? 0.94 : (dark ? 0.90 : 0.92))
        })()
        : graphite ? "transparent"
        : (glass
            ? (dark
                ? Qt.tint(
                    Qt.tint(
                        Qt.rgba(surfaceContainer.r, surfaceContainer.g, surfaceContainer.b, amoled ? 0.48 : 0.34),
                        Qt.rgba(1, 1, 1, amoled ? 0.045 : 0.06)
                    ),
                    Qt.rgba(primary.r, primary.g, primary.b, 0.06)
                )
                : Qt.tint(
                    Qt.rgba(1, 1, 1, 0.58),
                    Qt.rgba(primary.r, primary.g, primary.b, 0.05)
                ))
            : (amoled
                ? Qt.tint(surfaceContainer, Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b, 0.08))
                : (bloomLight ? surface : tonedSurface)))
    // Bloom's surface with a touch of the seed: cards in the dark, the page
    // in the light.
    readonly property color tonedSurface: Qt.tint(
        surfaceContainer,
        Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b, isPhoneSeed ? (dark ? 0.28 : 0.36) : (dark ? 0.16 : 0.22)))
    // What a filled box straight on the page (a search field, a bubble that
    // came in, a row under the pointer) is drawn in: `fill` where that stands
    // out, and the cards' light tone on Bloom's deeper light page.
    function pageFill(fill) { return bloomLight ? surface : fill }
    // Hive: a faint honey edge, like wax around a cell.
    readonly property color cardBorder: fluent
        ? (dark ? Qt.rgba(0, 0, 0, 0.10) : Qt.rgba(0, 0, 0, 0.059))
        : hive
        ? Qt.rgba(primary.r, primary.g, primary.b, hiveAmoled ? 0.20 : (dark ? 0.14 : 0.16))
        : graphite ? outlineVariant
        : (glass
            ? (dark ? Qt.rgba(1, 1, 1, 0.14) : Qt.rgba(1, 1, 1, 0.58))
            : (amoled ? "#1D1F27" : "transparent"))
    readonly property color tileColor: fluent
        ? (dark ? Qt.rgba(1, 1, 1, 0.061) : Qt.rgba(1, 1, 1, 0.70))
        : hive
        ? Qt.tint(surfaceContainerHigh, Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b,
                                                hiveAmoled ? 0.12 : (dark ? 0.14 : 0.20)))
        : graphite ? "transparent"
        : (glass
            ? Qt.tint(
                Qt.rgba(1, 1, 1, dark ? (amoled ? 0.07 : 0.095) : 0.54),
                Qt.rgba(primary.r, primary.g, primary.b, dark ? 0.07 : 0.05)
            )
            : (bloomLight ? secondaryContainer
                : amoled
                ? Qt.tint(surfaceContainerHigh, Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b, 0.10))
                : Qt.tint(
                    surfaceContainerHigh,
                    Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b, isPhoneSeed ? 0.32 : 0.18)
                )))
    // Home keeps its own look in Bloom's light mode: toned cards on the light
    // page (MainWindow, "pages"), and tiles a step deeper than the cards.
    readonly property color homeCardColor: bloomLight ? tonedSurface : cardColor
    readonly property color homeTileColor: bloomLight
        ? Qt.tint(surfaceContainerHigh, Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b, isPhoneSeed ? 0.42 : 0.24))
        : tileColor
    readonly property color heroColor: fluent ? cardColor
        : hive
        ? Qt.tint(surface, Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b,
                                   hiveAmoled ? 0.42 : (dark ? 0.55 : 0.62)))
        : graphite ? "transparent"
        : Qt.tint(
            ambientBlurActive
                ? Qt.rgba(surface.r, surface.g, surface.b, glass ? (amoled ? 0.44 : (dark ? 0.30 : 0.46)) : (dark ? 0.65 : 0.72))
                : (amoled ? "#090A0E" : surface),
            Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b, glass ? (dark ? 0.26 : 0.32) : (amoled ? 0.32 : 0.68))
        )
    // The hero's edge where it draws one (HomeCardFrame): Hive AMOLED's deep
    // honey card gets a honey hairline instead of glowing.
    readonly property color heroBorder: hiveAmoled ? Qt.rgba(primary.r, primary.g, primary.b, 0.22) : outlineVariant
    readonly property color heroContent: graphite || fluent ? surfaceContent : primaryContainerContent
    // Hive's rail is the comb itself; Fluent's sits straight on Mica.
    readonly property color railColor: graphite || hive || fluent ? "transparent"
        : (glass
            ? Qt.rgba(surfaceLow.r, surfaceLow.g, surfaceLow.b, amoled ? 0.40 : (dark ? 0.28 : 0.42))
            : (amoled
                ? "#030305"
                : Qt.tint(
                    surfaceLow,
                    Qt.rgba(primaryContainer.r, primaryContainer.g, primaryContainer.b, isPhoneSeed ? (dark ? 0.24 : 0.32) : (dark ? 0.14 : 0.18))
                )))
    readonly property color indicator: graphite ? surfaceContent
        : (hive ? primaryContainer : (fluent ? subtleFillSecondary : secondaryContainer))
    // The side bar's mark on the page that's shown.
    readonly property color railMark: glass
        ? Qt.tint(Qt.rgba(1, 1, 1, dark ? 0.16 : 0.78), Qt.rgba(primary.r, primary.g, primary.b, dark ? 0.26 : 0.18))
        : (fluent ? primary : indicator)
    readonly property color indicatorContent: graphite ? surface
        : (hive ? primaryContainerContent : (fluent ? surfaceContent : secondaryContainerContent))

    // ---- Fluent (WinUI 3) fills and strokes ----
    // Subtle fills: hover, selection and press on borderless things (nav items, list rows).
    readonly property color subtleFillSecondary: dark ? Qt.rgba(1, 1, 1, 0.061) : Qt.rgba(0, 0, 0, 0.037)
    readonly property color subtleFillTertiary: dark ? Qt.rgba(1, 1, 1, 0.042) : Qt.rgba(0, 0, 0, 0.024)
    // Control fills: rest, hover, pressed, and the off toggle's knob track.
    readonly property color controlFill: dark ? Qt.rgba(1, 1, 1, 0.061) : Qt.rgba(1, 1, 1, 0.70)
    readonly property color controlFillHover: dark ? Qt.rgba(1, 1, 1, 0.084) : Qt.rgba(0.976, 0.976, 0.976, 0.50)
    readonly property color controlFillPressed: dark ? Qt.rgba(1, 1, 1, 0.033) : Qt.rgba(0.976, 0.976, 0.976, 0.30)
    readonly property color controlAltFill: dark ? Qt.rgba(0, 0, 0, 0.10) : Qt.rgba(0, 0, 0, 0.024)
    // Control strokes: the hairline, and the darker edge at the bottom of a raised control.
    readonly property color controlStroke: dark ? Qt.rgba(1, 1, 1, 0.07) : Qt.rgba(0, 0, 0, 0.059)
    readonly property color controlStrokeBottom: dark ? Qt.rgba(1, 1, 1, 0.035) : Qt.rgba(0, 0, 0, 0.16)
    // The strong stroke and knob of an off toggle or an unchecked box.
    readonly property color controlStrong: dark ? Qt.rgba(1, 1, 1, 0.545) : Qt.rgba(0, 0, 0, 0.447)
    // The page layer over Mica, with its stroke.
    readonly property color layerFill: dark ? Qt.rgba(0.227, 0.227, 0.227, 0.30) : Qt.rgba(1, 1, 1, 0.50)
    readonly property color layerStroke: dark ? Qt.rgba(0, 0, 0, 0.10) : Qt.rgba(0, 0, 0, 0.059)
    // Hive: the honey halo around a primary control on hover. None on pure
    // black (focus rings still show).
    readonly property color glow: hiveAmoled ? "transparent" : Qt.rgba(primary.r, primary.g, primary.b, dark ? 0.30 : 0.22)
    // The token includes the CSS offset, which Button draws separately.
    readonly property color buttonShadow: graphite ? String(palette.buttonShadow || "transparent").split(" ").pop() : "transparent"
    // Black over black needs more to dim what's behind.
    readonly property color scrim: Qt.rgba(0, 0, 0, hiveAmoled ? 0.72 : (dark ? 0.5 : 0.32))

    // ---- Shape ----
    readonly property var shape: graphite ? Tokens.data.themes.graphite.shape
        : (hive ? Tokens.data.themes.hive.shape
            : (fluent ? Tokens.data.themes.fluent.shape : Tokens.data.themes.bloom.shape))
    readonly property int radiusXs: shape.xs
    readonly property int radiusSm: shape.sm
    readonly property int radiusMd: shape.md
    readonly property int radiusLg: shape.lg
    readonly property int radiusXl: shape.xl
    // "Pill": half the height of whatever uses it, in Bloom. Graphite and
    // Fluent use their own small corner instead.
    function pill(height) { return graphite || fluent ? shape.full : height / 2 }

    // ---- Type ----
    // The app is in Chinese, Japanese or Korean, written mostly in characters
    // that tight tracking crowds. Follows a language switch live; the text
    // drawing choice (#733) can key off it too.
    readonly property bool cjk: /^(zh|ja|ko)/.test(Preferences.uiLanguage)
    // The app is in Arabic or Persian, whose letters join: any tracking pulls
    // them apart.
    readonly property bool arabic: /^(ar|fa)/.test(Preferences.uiLanguage)
    // Bundled with the app (assets/fonts).
    // Fluent uses Windows' own Segoe UI Variable where it's installed.
    readonly property var _fontFamilies: Qt.fontFamilies()
    function firstFont(names, fallback) {
        for (let i = 0; i < names.length; i++) {
            if (_fontFamilies.indexOf(names[i]) >= 0)
                return names[i]
        }
        return fallback
    }
    readonly property string fluentText: firstFont(["Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI"], "Figtree")
    readonly property string fluentDisplay: firstFont(["Segoe UI Variable Display", "Segoe UI Variable", "Segoe UI"], "Figtree")
    // The font picked in Settings (#733): "" for the theme's own, "system",
    // or a family name.
    readonly property string fontChoice: Preferences.fontFamily
    // The system's UI font. Qt names Windows 11's Segoe UI, whose Variable
    // cut is the one Windows' own apps draw with. Qt resolves its own name
    // elsewhere (.AppleSystemUIFont on macOS), so it isn't looked up.
    readonly property string systemFont: Qt.platform.os === "windows"
        ? firstFont(["Segoe UI Variable Text", "Segoe UI"], Preferences.systemFont || "")
        : (Preferences.systemFont || "")
    // The picked family, or "" for the theme's: also when the picked one
    // isn't installed any more. The list read at start answers almost
    // always; a font added since is looked up again.
    readonly property string pickedFont: fontChoice === "" ? ""
        : (fontChoice === "system" ? systemFont
            : (_fontFamilies.indexOf(fontChoice) >= 0 || Qt.fontFamilies().indexOf(fontChoice) >= 0
                ? fontChoice : ""))
    // A picked font replaces the theme's everywhere, Graphite's serif
    // headings and mono labels included; only codes keep the mono.
    readonly property bool fontPicked: pickedFont !== ""
    readonly property string fontUi: fontPicked ? pickedFont : (fluent ? fluentText : "Figtree")
    readonly property string fontDisplay: fontPicked ? pickedFont
        : (graphiteType ? "Instrument Serif" : (fluent ? fluentDisplay : "Figtree"))
    readonly property string fontMono: "Space Mono"
    // Graphite's capitals (Txt, "overline"): mono, unless a font is picked.
    // Space Mono has no Arabic, Chinese, Japanese or Korean, where a stand-in
    // drew thin typewriter letters, and capitals mean nothing there.
    readonly property bool monoLabels: graphiteType && !arabic && !cjk
    readonly property string fontLabel: monoLabels && !fontPicked ? fontMono : fontUi
    // Fonts with a weight axis that Txt sets to its exact weight.
    function variableFont(family) {
        return family === "Figtree" || family.startsWith("Segoe UI Variable")
    }
    // Upright at `weight` (#733): a variable font with a slant axis, such as
    // Google Sans Flex, can otherwise come out in one of its slanted
    // instances, the whole app in italics. Fonts without these axes ignore
    // them.
    function uprightAxes(weight) {
        return { "wght": weight, "ital": 0, "slnt": 0 }
    }
    // The variable axes for text in `family` at `weight`: a picked font
    // upright, the theme's own at their exact weight.
    function fontAxes(family, weight) {
        if (fontPicked && family === pickedFont)
            return uprightAxes(weight)
        return variableFont(family) ? { "wght": weight } : {}
    }
    // The same for text at the regular weight outside Txt (text fields).
    readonly property var fieldAxes: fontPicked ? uprightAxes(400) : ({})

    // How text is drawn (#785): the system's renderer, lined up with the
    // pixels ("sharp"), Qt's with exact shapes ("smooth"), or "auto": the
    // system's in Fluent and for Chinese and Japanese on Windows below 150%
    // scale, as decided in Rust (#1155, #1163). macOS has no choice.
    readonly property int textRenderType: Qt.platform.os === "osx" ? Text.QtRendering
        : (Preferences.textRendering === "sharp" ? Text.NativeRendering
            : (Preferences.textRendering === "smooth" ? Text.QtRendering
                : (Preferences.defaultNativeText ? Text.NativeRendering : Text.QtRendering)))

    // Text size (#733), on top of App size: 1, 1.12 or 1.25.
    readonly property real textScale: Preferences.textSize > 0 ? Preferences.textSize / 100 : 1
    // A design size in pixels at the picked text size, for text outside Txt.
    function textPx(size) { return Math.max(1, Math.round(size * textScale)) }
    // How far Arabic and Persian letters at `px` pixels reach below their line, which is
    // as tall as in other languages: what cuts text off at its edge leaves this much more.
    // In another language only while `text` has such letters (#1914).
    function belowLine(px, text) {
        return arabic || /[\u0600-\u06ff\u0750-\u077f\u0870-\u08ff\ufb50-\ufdff\ufe70-\ufefc]/.test(text)
            ? Math.ceil(px * 0.22) : 0
    }
    // Caption button glyphs: Segoe Fluent Icons ships with Windows 11 only;
    // Windows 10's Segoe MDL2 Assets has the same code points.
    readonly property string captionIconFont: _fontFamilies.indexOf("Segoe Fluent Icons") >= 0
        ? "Segoe Fluent Icons" : "Segoe MDL2 Assets"
    readonly property var typography: Tokens.data.typography
    readonly property var labelStyle: graphite ? Tokens.data.themes.graphite.label
        : (hive ? Tokens.data.themes.hive.label
            : (fluent ? Tokens.data.themes.fluent.label : Tokens.data.themes.bloom.label))

    // ---- Icons (tokens.json "icons"; drawn by Icon and PathIcon) ----
    readonly property var iconTokens: Tokens.data.icons
    // The size ramp, logical px. Nothing else: Icon snaps to it.
    readonly property int icon2xs: iconTokens.sizes["2xs"]
    readonly property int iconXs: iconTokens.sizes.xs
    readonly property int iconSm: iconTokens.sizes.sm
    readonly property int iconMd: iconTokens.sizes.md
    readonly property int iconLg: iconTokens.sizes.lg
    readonly property int iconXl: iconTokens.sizes.xl
    readonly property int icon2xl: iconTokens.sizes["2xl"]
    readonly property var iconRamp: [icon2xs, iconXs, iconSm, iconMd, iconLg, iconXl, icon2xl]
    readonly property int iconWeight: iconTokens.weight
    // Settings › Appearance's lighter, larger glyphs: their weight and the
    // optical size they're drawn at, whatever their size.
    readonly property int iconLightWeight: iconTokens.light.weight
    readonly property int iconLightOpticalSize: iconTokens.light.opticalSize
    // Grade: lighter strokes for light ink on a dark surface, which looks heavier.
    readonly property int iconGradeLight: iconTokens.grade.light
    readonly property int iconGradeDark: iconTokens.grade.dark
    readonly property int iconGrade: dark ? iconGradeDark : iconGradeLight
    // The ramp step nearest `px`; halfway goes to the larger step.
    function iconSize(px) {
        const ramp = iconRamp
        let best = ramp[0]
        for (let i = 1; i < ramp.length; i++) {
            if (Math.abs(ramp[i] - px) <= Math.abs(best - px))
                best = ramp[i]
        }
        return best
    }
    // The font's optical size for an icon of `px`: it thickens strokes at small sizes.
    function iconOpticalSize(px) {
        return Math.max(iconTokens.opticalSize.min, Math.min(iconTokens.opticalSize.max, px))
    }
    // The mark's honey, whatever the theme's seed (tokens.json "brand").
    readonly property color brandMark: dark ? Tokens.data.brand.markDark : Tokens.data.brand.markLight
    // Answer and end call: the one telephony exception to "no green".
    readonly property color callAccept: Tokens.data.call.accept
    readonly property color callAcceptContent: Tokens.data.call.onAccept
    readonly property color callEnd: Tokens.data.call.end
    readonly property color callEndContent: Tokens.data.call.onEnd

    // ---- Layout and spacing ----
    readonly property var layout: Tokens.data.layout.desktop
    readonly property int railWidth: layout.railWidth
    readonly property int topBarHeight: layout.topBarHeight
    readonly property int contentPadding: layout.contentPadding
    // From the top bar to a page's first card.
    readonly property int pageTop: layout.pageTop
    readonly property int gutter: layout.gutter
    function space(step) { return Tokens.data.spacing.scale[step] }

    // Focus rings show for keyboard focus only, not after a click (TapHandler
    // doesn't take activeFocus on click; activeFocus on a control comes from Tab).
    function focusVisible(item) {
        return item !== null && item !== undefined && item.activeFocus
            && (item.focusReason === undefined
                || item.focusReason === Qt.TabFocusReason
                || item.focusReason === Qt.BacktabFocusReason)
    }

    // A translated percent sign before a number can look like another %1.
    // Replace only placeholders from the original text, never from an argument.
    // `%L1` writes a whole number in the language's own digits, as arg() does.
    function formatArgs(pattern, values, locale) {
        return pattern.replace(/%(L?)([1-9][0-9]?)/g, (match, own, n) => {
            if (n > values.length)
                return match
            const value = values[n - 1]
            return own && /^[0-9]+$/.test(String(value))
                ? Number(value).toLocaleString(locale || Qt.locale(), "f", 0) : value
        })
    }

    // A text field's grey hint shows only while the field is empty. What an
    // input method is still composing (pinyin before it's committed, #857)
    // is in preeditText, not text, so the hint has to check both or it sits
    // on top of the letters being typed.
    function hintShown(field) {
        return field !== null && field !== undefined && field.text.length === 0
            && (field.preeditText === undefined || field.preeditText.length === 0)
    }

    // ---- Motion (docs/technical/motion.md) ----
    // The springs, for MotionSpring's `feel`.
    readonly property var _motion: Tokens.data.motion.desktop
    // Pages, sheets, something opening, a card growing, a gap closing.
    readonly property var springMove: _motion.spring.move
    // A knob, a press, a badge.
    readonly property var springSmall: _motion.spring.small
    // A marker's two edges (Marker).
    readonly property var springLead: _motion.spring.markerLead
    readonly property var springTrail: _motion.spring.markerTrail
    // springSmall as an easing curve over `smallTime` ms (Lively), from the
    // spring's own places and speeds at three moments.
    readonly property int smallTime: 280
    readonly property var smallCurve: {
        const w = Math.sqrt(springSmall.stiffness)
        const z = Math.min(0.999, springSmall.damping / (2 * w))
        const wd = w * Math.sqrt(1 - z * z)
        const place = t => 1 - Math.exp(-z * w * t) * (Math.cos(wd * t) + z * w / wd * Math.sin(wd * t))
        const speed = t => (place(t + 1e-4) - place(t - 1e-4)) / 2e-4
        const all = smallTime / 1000
        const at = [0, all / 4, all * 4 / 7, all]
        const out = []
        for (let i = 0; i < 3; i++) {
            const a = at[i], b = at[i + 1], third = (b - a) / 3
            const last = i === 2
            const end = last ? 1 : place(b)
            out.push((a + third) / all, i === 0 ? 0 : place(a) + speed(a) * third,
                     (b - third) / all, last ? end : end - speed(b) * third, b / all, end)
        }
        return out
    }
    // How far a page comes and goes, and a row, in pixels.
    readonly property int pageTravel: _motion.pageTravel
    readonly property int leaveTravel: _motion.leaveTravel
    readonly property int rowTravel: _motion.rowTravel
    // How small a menu is as it starts out of its button.
    readonly property real menuScale: _motion.menuScale
    // How long something takes to go, in ms.
    readonly property int leaveTime: reduceMotion ? fadeFast : _motion.leave
    // The wait of the nth thing (from 0) that comes with others.
    function stagger(n) {
        return reduceMotion ? 0 : Math.max(0, Math.min(n, _motion.staggerMost - 1)) * _motion.stagger
    }
    readonly property int fadeFast: Tokens.data.motion.fade.fast
    readonly property int fadeNormal: Tokens.data.motion.fade.normal
    readonly property int moveLarge: 240
    // Fluent controls don't move or shrink: they change fill.
    readonly property real pressScale: reduceMotion || fluent ? 1 : Tokens.data.motion.pressScale
    // Windows uses the arrow over controls; the hand is for links.
    readonly property int controlCursor: fluent ? Qt.ArrowCursor : Qt.PointingHandCursor
}
