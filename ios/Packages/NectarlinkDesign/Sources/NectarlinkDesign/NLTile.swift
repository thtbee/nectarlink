// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

public enum NLTileState: Sendable, Equatable {
    case normal
    /// Switched on: filled in the main color.
    case on
    /// On its way to the PC.
    case loading
    /// Can't be used now: an edge without a fill.
    case unavailable
    /// The PC doesn't allow it yet. Stays tappable, to say how to turn it on.
    case locked
    /// It didn't work. Shown until the next try.
    case failed
}

/// A square of a grid: Remote, Deck, Scan, Lock, a Deck key.
public struct NLTile: View {
    private let title: String
    private let subtitle: String?
    private let icon: NLIcon?
    private let picture: Image?
    private let state: NLTileState
    private let action: () -> Void

    public init(
        _ title: String, subtitle: String? = nil, icon: NLIcon, state: NLTileState = .normal,
        action: @escaping () -> Void
    ) {
        self.title = title
        self.subtitle = subtitle
        self.icon = icon
        picture = nil
        self.state = state
        self.action = action
    }

    /// A tile with a picture of its own: what a Deck key shows on the PC.
    public init(
        _ title: String, subtitle: String? = nil, picture: Image?, state: NLTileState = .normal,
        action: @escaping () -> Void
    ) {
        self.title = title
        self.subtitle = subtitle
        icon = nil
        self.picture = picture
        self.state = state
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            TileLabel(title: title, subtitle: subtitle, icon: icon, picture: picture, state: state)
        }
        .buttonStyle(TileStyle(state: state))
        .disabled(state == .unavailable)
        .allowsHitTesting(state != .loading)
        .accessibilityLabel([title, subtitle].compactMap(\.self).joined(separator: ", "))
        .accessibilityValue(spoken)
        .accessibilityAddTraits(state == .on ? .isSelected : [])
        .sensoryFeedback(.error, trigger: state) { $1 == .failed }
    }

    private var spoken: String {
        switch state {
        case .normal, .unavailable, .on: ""
        case .loading: NLWords.loading
        case .locked: NLWords.locked
        case .failed: NLWords.failed
        }
    }
}

private struct TileLabel: View {
    let title: String
    let subtitle: String?
    let icon: NLIcon?
    let picture: Image?
    let state: NLTileState
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .body) private var pictureSize: CGFloat = 28

    var body: some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(HStackLayout(spacing: NLSpace.sm))
            : AnyLayout(VStackLayout(alignment: .leading, spacing: NLSpace.xs))
        layout {
            HStack(alignment: .top, spacing: 0) {
                symbol
                if !typeSize.isAccessibilitySize {
                    Spacer(minLength: NLSpace.xxs)
                    badge
                }
            }
            if !typeSize.isAccessibilitySize { Spacer(minLength: 0) }
            VStack(alignment: .leading, spacing: 1) {
                NLText(title, .callout).fontWeight(.semibold)
                if let subtitle { NLText(subtitle, .caption).opacity(0.85) }
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            if typeSize.isAccessibilitySize { badge }
        }
        .padding(NLSpace.sm)
        .frame(maxWidth: .infinity, minHeight: typeSize.isAccessibilitySize ? 64 : 84, alignment: .topLeading)
    }

    @ViewBuilder private var symbol: some View {
        if state == .loading {
            NLSpinner().frame(minHeight: Tokens.iconLarge)
        } else if let icon {
            NLIconView(icon, .large)
        } else if let picture {
            picture.resizable().scaledToFit()
                .frame(width: min(pictureSize, 48), height: min(pictureSize, 48))
                .accessibilityHidden(true)
        }
    }

    @ViewBuilder private var badge: some View {
        switch state {
        case .locked: NLIconView(.locked, .small)
        case .failed: NLIconView(.error, .small)
        default: EmptyView()
        }
    }
}

private struct TileStyle: ButtonStyle {
    let state: NLTileState

    func makeBody(configuration: Configuration) -> some View {
        Look(state: state, configuration: configuration)
    }

    private struct Look: View {
        let state: NLTileState
        let configuration: Configuration
        @Environment(\.nlTheme) private var theme
        @Environment(\.nlSurface) private var surface
        @Environment(\.isEnabled) private var isEnabled

        var body: some View {
            let ink = theme.ink(surface)
            let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
            let words = !isEnabled ? ink.text.opacity(theme.unavailable)
                : state == .on ? theme.colors.onPrimary
                : state == .failed ? ink.danger : surface == .page ? theme.colors.text : ink.onTile
            configuration.label
                .foregroundStyle(words)
                .background { if isEnabled { shape.fill(fill(ink)) } }
                .overlay { if let edge = edge(ink) { shape.strokeBorder(edge, lineWidth: 1) } }
                .overlay { shape.fill(words.opacity(configuration.isPressed ? 0.12 : 0)) }
                .modifier(PressEffect(pressed: configuration.isPressed))
                .contentShape(shape)
                .nlAnimation(.snappy, value: state)
        }

        /// On the page a tile is a small card, on a card a tile of the card's.
        private func fill(_ ink: NLInk) -> Color {
            if state == .on { return theme.colors.primary }
            return surface == .page ? theme.colors.card : theme.isGraphite ? theme.colors.card : ink.tile
        }

        private func edge(_ ink: NLInk) -> Color? {
            if !isEnabled { return ink.line }
            if state == .failed { return ink.danger }
            if state == .on { return nil }
            return theme.isGraphite || theme.moreContrast ? ink.line : nil
        }
    }
}

/// Tiles side by side, as many as fit, or one under the other at the largest text sizes.
public struct NLTileGrid<Content: View>: View {
    private let minimum: CGFloat
    private let content: Content
    @Environment(\.dynamicTypeSize) private var typeSize

    /// - Parameter minimum: The narrowest a tile gets at the standard text size.
    public init(minimum: CGFloat = 100, @ViewBuilder content: () -> Content) {
        self.minimum = minimum
        self.content = content()
    }

    public var body: some View {
        let columns = typeSize.isAccessibilitySize
            ? [GridItem(.flexible())]
            : [GridItem(.adaptive(minimum: minimum * (typeSize > .xxLarge ? 1.4 : 1)), spacing: NLSpace.gutter)]
        LazyVGrid(columns: columns, spacing: NLSpace.gutter) { content }
    }
}
