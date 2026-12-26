// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// What a view sits on. A card tells its contents, so words and tiles fit it.
public enum NLSurface: Sendable, Hashable {
    /// The page itself.
    case page
    /// An ordinary card.
    case card
    /// The one card that matters most: the PC on Home.
    case hero
}

/// A color as 0xRRGGBB, for the sums a `Color` can't do.
struct RGB: Equatable, Sendable {
    var hex: UInt32

    init(_ hex: UInt32) {
        self.hex = hex
    }

    private var parts: [Double] {
        [16, 8, 0].map { Double((hex >> $0) & 0xFF) / 255 }
    }

    /// `other` laid over this one at `amount`, as one opaque color.
    func blended(with other: RGB, _ amount: Double) -> RGB {
        let mixed = zip(parts, other.parts).map { $0 + ($1 - $0) * amount }
        return RGB(mixed.reduce(0) { $0 << 8 | UInt32(($1 * 255).rounded()) })
    }

    /// WCAG's relative luminance.
    var luminance: Double {
        let linear = parts.map { $0 <= 0.03928 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    }

    func contrast(with other: RGB) -> Double {
        let bright = max(luminance, other.luminance)
        let dark = min(luminance, other.luminance)
        return (bright + 0.05) / (dark + 0.05)
    }

    var color: Color {
        let p = parts
        return Color(.sRGB, red: p[0], green: p[1], blue: p[2])
    }
}

/// Every color of a theme as numbers. `NLColors` shows them; the tests measure them.
struct ColorRoles: Equatable, Sendable {
    /// The colors of what's written on one surface.
    struct Ink: Equatable, Sendable {
        var background: RGB
        var text: RGB
        var secondary: RGB
        /// Links and quiet buttons.
        var accent: RGB
        var tile: RGB
        var onTile: RGB
        /// Hairlines, and the edge of something that can't be used now.
        var line: RGB
        /// The edge of a button.
        var outline: RGB
        var danger: RGB
        var warning: RGB
    }

    var primary: RGB
    var onPrimary: RGB
    /// Behind Apple's paste button, whose words are always white.
    var paste: RGB
    var danger: RGB
    var onDanger: RGB
    var page: Ink
    var card: Ink
    var hero: Ink
    /// The line around a card, where a card isn't seen by its fill.
    var cardBorder: RGB?
    var heroBorder: RGB?

    init(look: NLLook, dark: Bool, seed: NLSeed, moreContrast: Bool) {
        let p: Palette = switch look {
        case .bloom: dark ? Tokens.bloomDark(seed) : Tokens.bloomLight(seed)
        case .graphite: dark ? Tokens.graphiteSlate : Tokens.graphitePaper
        }
        primary = RGB(p.primary)
        onPrimary = RGB(p.onPrimary)
        // Apple draws no edge here. A dark container without a color of its own (Graphite's, and
        // Bloom's grey) is nearly what it stands on, so it's made lighter.
        let container = RGB(p.primaryContainer), below = RGB(look == .graphite ? p.surface : p.surfaceContainer)
        let isSeen = container.contrast(with: below) >= 1.5
        paste = !dark ? RGB(p.primary) : isSeen ? container : container.blended(with: RGB(0xFFFFFF), 0.25)
        danger = RGB(p.error)
        onDanger = RGB(p.onError)

        let text = RGB(p.onSurface)
        let secondary = moreContrast ? text : RGB(p.onSurfaceVariant)
        let line = moreContrast ? RGB(p.outline) : RGB(p.outlineVariant)
        let outline = moreContrast ? RGB(p.onSurfaceVariant) : RGB(p.outline)
        // In light Bloom the page takes the container's tone and cards the surface's, so a
        // card stands out from the page and a tile from the card. In dark the container is
        // already the lighter one. Graphite's cards are the page's own color inside a line.
        let lightBloom = look == .bloom && !dark
        let pageColor = RGB(lightBloom ? p.surfaceContainer : p.surface)
        let cardColor = RGB(look == .graphite ? p.surface : lightBloom ? p.surface : p.surfaceContainer)
        let tile = RGB(look == .bloom && dark ? p.surfaceContainerHighest : p.secondaryContainer)
        func ink(on background: RGB) -> Ink {
            Ink(
                background: background, text: text, secondary: secondary, accent: RGB(p.primary),
                tile: tile, onTile: text, line: line, outline: outline,
                danger: RGB(p.error), warning: RGB(p.warning)
            )
        }
        page = ink(on: pageColor)
        card = ink(on: cardColor)

        switch look {
        case .graphite:
            hero = ink(on: cardColor)
            cardBorder = line
            heroBorder = outline
        case .bloom:
            let fill = RGB(p.primaryContainer)
            let onFill = RGB(p.onPrimaryContainer)
            hero = Ink(
                background: fill, text: onFill,
                secondary: moreContrast ? onFill : onFill.blended(with: fill, 0.2),
                accent: onFill,
                tile: fill.blended(with: onFill, 0.1), onTile: onFill,
                line: fill.blended(with: onFill, moreContrast ? 0.6 : 0.24),
                outline: fill.blended(with: onFill, moreContrast ? 0.8 : 0.5),
                // On a colored card the words carry the meaning, not a second color.
                danger: onFill, warning: onFill
            )
            cardBorder = moreContrast ? line : nil
            heroBorder = moreContrast ? RGB(p.primary) : nil
        }
    }
}

/// The colors of the theme in use. Screens take them from here, never raw ones.
///
/// There's no green: connected and done are `primary`. What the words on a card should be
/// colored depends on the card, so take those from `NLTheme.ink(_:)`, or leave it to the
/// components, which do.
public struct NLColors: Equatable, Sendable {
    /// The main action, what's on, and connected.
    public let primary: Color
    public let onPrimary: Color
    /// What can't be undone, and what went wrong.
    public let danger: Color
    public let onDanger: Color
    public let warning: Color

    public let page: Color
    public let card: Color
    public let hero: Color
    /// A tile or a quiet button on a card.
    public let tile: Color
    public let onTile: Color

    /// Words on the page and on cards.
    public let text: Color
    public let textSecondary: Color
    /// Hairlines.
    public let line: Color
    /// The edge of a button.
    public let outline: Color

    let cardBorder: Color?
    let heroBorder: Color?

    init(_ roles: ColorRoles) {
        primary = roles.primary.color
        onPrimary = roles.onPrimary.color
        danger = roles.danger.color
        onDanger = roles.onDanger.color
        warning = roles.page.warning.color
        page = roles.page.background.color
        card = roles.card.background.color
        hero = roles.hero.background.color
        tile = roles.card.tile.color
        onTile = roles.card.onTile.color
        text = roles.card.text.color
        textSecondary = roles.card.secondary.color
        line = roles.card.line.color
        outline = roles.card.outline.color
        cardBorder = roles.cardBorder?.color
        heroBorder = roles.heroBorder?.color
    }
}

/// The colors of what's on one surface (`NLTheme.ink(_:)`).
public struct NLInk: Equatable, Sendable {
    public let text: Color
    public let secondary: Color
    public let accent: Color
    public let tile: Color
    public let onTile: Color
    public let line: Color
    public let outline: Color
    public let danger: Color
    public let warning: Color

    init(_ ink: ColorRoles.Ink) {
        text = ink.text.color
        secondary = ink.secondary.color
        accent = ink.accent.color
        tile = ink.tile.color
        onTile = ink.onTile.color
        line = ink.line.color
        outline = ink.outline.color
        danger = ink.danger.color
        warning = ink.warning.color
    }
}
