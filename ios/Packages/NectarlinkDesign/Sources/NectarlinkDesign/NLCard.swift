// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

public enum NLCardKind: Sendable {
    case plain
    /// The one card that matters most on a page: the PC on Home.
    case hero
}

/// An opaque card. What's inside knows what it sits on (`EnvironmentValues.nlSurface`).
public struct NLCard<Content: View>: View {
    private let kind: NLCardKind
    private let padding: CGFloat
    private let content: Content

    public init(_ kind: NLCardKind = .plain, padding: CGFloat = NLSpace.md, @ViewBuilder content: () -> Content) {
        self.kind = kind
        self.padding = padding
        self.content = content()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: NLSpace.sm) { content }
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .nlCardBackground(kind == .hero ? .hero : .card)
    }
}

extension View {
    /// A card's fill, corners and line, for a card with a layout of its own.
    public func nlCardBackground(_ surface: NLSurface = .card) -> some View {
        modifier(CardBackground(surface: surface))
    }
}

private struct CardBackground: ViewModifier {
    let surface: NLSurface
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: surface == .hero ? theme.shape.hero : theme.shape.card, style: .continuous)
        let border = surface == .hero ? theme.colors.heroBorder : theme.colors.cardBorder
        content
            .foregroundStyle(theme.ink(surface).text)
            .environment(\.nlSurface, surface)
            .background(surface == .hero ? theme.colors.hero : theme.colors.card, in: shape)
            .clipShape(shape)
            .overlay {
                if let border { shape.strokeBorder(border, lineWidth: 1).allowsHitTesting(false) }
            }
            .contentShape(shape)
    }
}

/// A group of rows: its name, one card with hairlines between the rows, and a line under it.
///
///     NLSection("Connection", footer: "…") {
///         NLRow("Wi-Fi", icon: .wifi, value: "Home")
///         NLToggleRow("Use mobile data", isOn: $mobile)
///     }
public struct NLSection<Content: View>: View {
    private let title: String?
    private let footer: String?
    private let content: Content
    @Environment(\.nlTheme) private var theme

    public init(_ title: String? = nil, footer: String? = nil, @ViewBuilder content: () -> Content) {
        self.title = title
        self.footer = footer
        self.content = content()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: NLSpace.xs) {
            if let title { NLSectionTitle(title) }
            VStack(spacing: 0) {
                Group(subviews: content) { rows in
                    ForEach(rows) { row in
                        if row.id != rows.first?.id { NLDivider().padding(.horizontal, NLSpace.md) }
                        row
                    }
                }
            }
            .nlCardBackground()
            if let footer {
                NLText(footer, .footnote)
                    .foregroundStyle(theme.ink(.page).secondary)
                    .padding(.horizontal, NLSpace.md)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

extension NLTheme {
    /// How far in the name over a card or a field stands: in Bloom over the card's words, in
    /// Graphite over its edge.
    func labelInset(on surface: NLSurface) -> CGFloat {
        surface == .page && !isGraphite ? NLSpace.md : 0
    }
}

/// A group's name over its card. A heading for VoiceOver.
public struct NLSectionTitle: View {
    private let title: String
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface

    public init(_ title: String) {
        self.title = title
    }

    public var body: some View {
        NLText(title, .label)
            .foregroundStyle(theme.ink(surface).secondary)
            .padding(.horizontal, theme.labelInset(on: surface))
            .accessibilityAddTraits(.isHeader)
    }
}

/// A hairline.
public struct NLDivider: View {
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.displayScale) private var scale

    public init() {}

    public var body: some View {
        theme.ink(surface).line
            .frame(height: theme.moreContrast ? 1 : 2 / max(scale, 2))
            .accessibilityHidden(true)
    }
}
