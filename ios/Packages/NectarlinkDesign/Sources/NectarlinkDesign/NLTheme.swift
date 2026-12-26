// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI
import UIKit

/// The two looks.
public enum NLLook: String, CaseIterable, Codable, Sendable, Identifiable {
    /// Soft filled cards and pills, in one color.
    case bloom
    /// Ink on paper, chalk on slate: hairlines, serif titles, mono labels.
    case graphite

    public var id: String { rawValue }
    /// The look's name. The same in every language.
    public var name: String {
        switch self {
        case .bloom: "Bloom"
        case .graphite: "Graphite"
        }
    }
}

public enum NLMode: String, CaseIterable, Codable, Sendable, Identifiable {
    case system, light, dark

    public var id: String { rawValue }
}

/// What someone chose under Appearance. The app keeps it and gives it to `nlTheme(_:)`.
public struct NLAppearance: Codable, Hashable, Sendable {
    public var look: NLLook
    public var mode: NLMode
    /// Bloom's color. Graphite has none.
    public var seed: NLSeed

    public init(look: NLLook = .bloom, mode: NLMode = .system, seed: NLSeed = .standard) {
        self.look = look
        self.mode = mode
        self.seed = seed
    }
}

/// Corner radii of the look in use.
public struct NLShape: Equatable, Sendable {
    /// Buttons: a pill, or Graphite's nearly square one.
    public let button: CGFloat
    /// Fields, tiles and blocks inside a card.
    public let tile: CGFloat
    /// Cards of rows.
    public let card: CGFloat
    /// A card that stands by itself.
    public let hero: CGFloat

    init(_ look: NLLook) {
        let scale = look == .bloom ? Tokens.bloomShape : Tokens.graphiteShape
        button = scale.full
        tile = scale.md
        card = scale.lg
        hero = look == .bloom ? scale.xl : scale.lg
    }
}

/// The theme in use: `@Environment(\.nlTheme) private var theme`.
public struct NLTheme: Equatable, Sendable {
    public let look: NLLook
    public let isDark: Bool
    public let seed: NLSeed
    public let moreContrast: Bool
    public let colors: NLColors
    public let shape: NLShape

    let roles: ColorRoles

    public init(look: NLLook = .bloom, dark: Bool = false, seed: NLSeed = .standard, moreContrast: Bool = false) {
        self.look = look
        isDark = dark
        self.seed = seed
        self.moreContrast = moreContrast
        roles = ColorRoles(look: look, dark: dark, seed: seed, moreContrast: moreContrast)
        colors = NLColors(roles)
        shape = NLShape(look)
    }

    /// The colors of what's written on `surface`.
    public func ink(_ surface: NLSurface) -> NLInk {
        switch surface {
        case .page: NLInk(roles.page)
        case .card: NLInk(roles.card)
        case .hero: NLInk(roles.hero)
        }
    }

    var isGraphite: Bool { look == .graphite }

    /// How strong the words on something that can't be used now are.
    var unavailable: Double { moreContrast ? 0.75 : 0.5 }
}

extension EnvironmentValues {
    @Entry public var nlTheme: NLTheme = NLTheme()
    /// What the view sits on. Cards set it.
    @Entry public var nlSurface: NLSurface = .page
    /// Nothing turns or pulses. For tests and pictures, which wait until the app is still.
    @Entry public var nlHoldsStill = false
}

extension View {
    /// Gives everything inside the chosen look, and the window its light or dark. Once, at the
    /// root of a scene.
    public func nlTheme(_ appearance: NLAppearance) -> some View {
        modifier(ThemeRoot(appearance: appearance, ownsWindow: true))
    }

    /// The chosen look in a widget or a Live Activity, where light or dark is the system's.
    public func nlWidgetTheme(_ appearance: NLAppearance) -> some View {
        modifier(ThemeRoot(appearance: appearance, ownsWindow: false))
    }
}

private struct ThemeRoot: ViewModifier {
    let appearance: NLAppearance
    let ownsWindow: Bool
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let theme = NLTheme(
            look: appearance.look, dark: colorScheme == .dark, seed: appearance.seed,
            moreContrast: contrast == .increased
        )
        let themed = content
            .environment(\.nlTheme, theme)
            .environment(\.nlSurface, .page)
            .tint(theme.colors.primary)
        if ownsWindow {
            themed.background { WindowStyle(mode: appearance.mode).accessibilityHidden(true) }
        } else {
            themed
        }
    }
}

/// Sets light or dark on the window itself: sheets and alerts follow it, and going back to
/// "system" works while one is open, which `preferredColorScheme(nil)` doesn't manage.
private struct WindowStyle: UIViewRepresentable {
    let mode: NLMode

    final class Marker: UIView {
        var style = UIUserInterfaceStyle.unspecified {
            didSet { window?.overrideUserInterfaceStyle = style }
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            window?.overrideUserInterfaceStyle = style
        }
    }

    func makeUIView(context: Context) -> Marker {
        let view = Marker()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: Marker, context: Context) {
        view.style = switch mode {
        case .system: .unspecified
        case .light: .light
        case .dark: .dark
        }
    }
}
