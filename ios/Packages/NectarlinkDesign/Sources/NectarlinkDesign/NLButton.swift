// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

public enum NLButtonKind: Sendable, CaseIterable {
    /// The one thing to do here.
    case primary
    /// Anything else there is to do.
    case secondary
    /// Quieter: an edge without a fill.
    case outline
    /// Only its words: Cancel, Not now.
    case plain
    /// What can't be undone: Shut down, Unpair, Delete.
    case danger
}

public enum NLButtonSize: Sendable {
    case regular
    /// Beside a line of text. The target stays 44 points.
    case compact
}

/// A button in the look. One that can't be used now is an edge without a fill.
///
///     NLButton("Pair a PC", icon: .pair) { router.pair() }
///     NLButton("Send", kind: .primary, isLoading: sending, fills: true) { … }
public struct NLButton: View {
    private let title: String
    private let icon: NLIcon?
    private let kind: NLButtonKind
    private let size: NLButtonSize
    private let isLoading: Bool
    private let fills: Bool
    private let action: () -> Void

    /// - Parameters:
    ///   - isLoading: Shows a spinner in the icon's place and takes no taps.
    ///   - fills: As wide as there's room.
    public init(
        _ title: String, icon: NLIcon? = nil, kind: NLButtonKind = .primary, size: NLButtonSize = .regular,
        isLoading: Bool = false, fills: Bool = false, action: @escaping () -> Void
    ) {
        self.title = title
        self.icon = icon
        self.kind = kind
        self.size = size
        self.isLoading = isLoading
        self.fills = fills
        self.action = action
    }

    public var body: some View {
        Button(role: kind == .danger ? .destructive : nil, action: action) {
            NLButtonLabel(title, icon: icon)
        }
        .buttonStyle(NLButtonStyle(kind, size: size, isLoading: isLoading, fills: fills))
    }
}

/// A button's words and icon, for a `Link`, a `ShareLink` or a `Menu` with an `NLButtonStyle`.
public struct NLButtonLabel: View {
    private let title: String
    private let icon: NLIcon?
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlButtonLoading) private var isLoading
    @Environment(\.nlButtonCompact) private var isCompact
    @Environment(\.dynamicTypeSize) private var typeSize

    public init(_ title: String, icon: NLIcon? = nil) {
        self.title = title
        self.icon = icon
    }

    public var body: some View {
        if typeSize.isAccessibilitySize {
            // The icon only takes the words' room when both don't fit on one line.
            ViewThatFits(in: .horizontal) {
                label.fixedSize(horizontal: true, vertical: false)
                if isLoading { label } else { words }
            }
        } else {
            label
        }
    }

    private var label: some View {
        HStack(spacing: NLSpace.xs) {
            if isLoading {
                NLSpinner()
            } else if let icon {
                NLIconView(icon, isCompact ? .small : .medium)
            }
            words
        }
    }

    private var words: some View {
        NLText(title, theme.isGraphite ? .label : isCompact ? .callout : .headline)
            .fontWeight(theme.isGraphite ? nil : .semibold)
            .multilineTextAlignment(.center)
    }
}

extension EnvironmentValues {
    @Entry var nlButtonLoading = false
    @Entry var nlButtonCompact = false
}

/// The style behind `NLButton`: `.buttonStyle(NLButtonStyle(.secondary))`.
public struct NLButtonStyle: ButtonStyle {
    private let kind: NLButtonKind
    private let size: NLButtonSize
    private let isLoading: Bool
    private let fills: Bool

    public init(
        _ kind: NLButtonKind = .primary, size: NLButtonSize = .regular, isLoading: Bool = false, fills: Bool = false
    ) {
        self.kind = kind
        self.size = size
        self.isLoading = isLoading
        self.fills = fills
    }

    public func makeBody(configuration: Configuration) -> some View {
        Look(kind: kind, size: size, isLoading: isLoading, fills: fills, configuration: configuration)
    }

    private struct Look: View {
        let kind: NLButtonKind
        let size: NLButtonSize
        let isLoading: Bool
        let fills: Bool
        let configuration: Configuration
        @Environment(\.nlTheme) private var theme
        @Environment(\.nlSurface) private var surface
        @Environment(\.isEnabled) private var isEnabled

        var body: some View {
            let ink = theme.ink(surface)
            // A pill on one line. On several it stays a rounded box rather than an egg.
            let shape = RoundedRectangle(cornerRadius: min(theme.shape.button, 30), style: .continuous)
            configuration.label
                .environment(\.nlButtonLoading, isLoading)
                .environment(\.nlButtonCompact, size == .compact)
                .foregroundStyle(words(ink))
                .padding(.horizontal, kind == .plain ? NLSpace.sm : size == .regular ? NLSpace.lg - 4 : NLSpace.md)
                .padding(.vertical, size == .regular ? NLSpace.sm : NLSpace.xs - 1)
                .frame(maxWidth: fills ? .infinity : nil)
                .frame(minHeight: size == .regular ? 50 : 36)
                .background { if isEnabled, let fill = fill(ink) { shape.fill(fill) } }
                .overlay { if let edge = edge(ink) { shape.strokeBorder(edge, lineWidth: 1) } }
                .background { offsetShadow(shape) }
                .overlay { shape.fill(words(ink).opacity(configuration.isPressed ? 0.12 : 0)) }
                .modifier(PressEffect(pressed: configuration.isPressed))
                .frame(minHeight: NLSpace.target)
                .contentShape(.rect)
                .allowsHitTesting(!isLoading)
                .accessibilityValue(isLoading ? NLWords.loading : "")
        }

        private func words(_ ink: NLInk) -> Color {
            guard isEnabled else { return ink.text.opacity(theme.unavailable) }
            return switch kind {
            case .primary: theme.colors.onPrimary
            case .danger: theme.colors.onDanger
            case .secondary: ink.onTile
            case .outline: ink.text
            case .plain: ink.accent
            }
        }

        private func fill(_ ink: NLInk) -> Color? {
            switch kind {
            case .primary: theme.colors.primary
            case .danger: theme.colors.danger
            case .secondary: ink.tile
            case .outline, .plain: nil
            }
        }

        private func edge(_ ink: NLInk) -> Color? {
            switch kind {
            case .plain: nil
            case _ where !isEnabled: ink.line
            case .outline: ink.outline
            case .secondary where theme.isGraphite || theme.moreContrast: ink.outline
            // On a dark sheet's glass the fill alone is hardly seen.
            case .secondary where theme.isDark && surface == .page: ink.line
            default: nil
            }
        }

        /// Graphite's main button stands on a flat, offset shadow, and goes down onto it.
        @ViewBuilder private func offsetShadow(_ shape: RoundedRectangle) -> some View {
            if theme.isGraphite, isEnabled, kind == .primary, size == .regular {
                shape.fill(theme.colors.line).offset(x: 3, y: 3).opacity(configuration.isPressed ? 0 : 1)
            }
        }
    }
}

/// Gives a little under the finger. With Reduce Motion on, only the color changes.
struct PressEffect: ViewModifier {
    let pressed: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .scaleEffect(pressed && !reduceMotion ? Tokens.pressScale : 1)
            .nlAnimation(.snappy, value: pressed)
    }
}

/// A round button with only an icon, in a card or over a picture. In a bar use Apple's own.
public struct NLIconButton: View {
    private let icon: NLIcon
    private let label: String
    private let kind: NLButtonKind
    private let isLoading: Bool
    private let action: () -> Void

    /// - Parameter label: What it does, for VoiceOver and Voice Control.
    public init(
        _ icon: NLIcon, label: String, kind: NLButtonKind = .plain, isLoading: Bool = false,
        action: @escaping () -> Void
    ) {
        self.icon = icon
        self.label = label
        self.kind = kind
        self.isLoading = isLoading
        self.action = action
    }

    public var body: some View {
        Button(role: kind == .danger ? .destructive : nil, action: action) {
            Group { if isLoading { NLSpinner() } else { NLIconView(icon, .medium) } }
                // As in Apple's bars: past this the icon would fill its button, and holding it shows
                // it large.
                .dynamicTypeSize(...DynamicTypeSize.xxLarge)
        }
        .buttonStyle(IconButtonStyle(kind: kind))
        .allowsHitTesting(!isLoading)
        .accessibilityLabel(label)
        .accessibilityValue(isLoading ? NLWords.loading : "")
        .accessibilityShowsLargeContentViewer { Label(label, systemImage: icon.systemName) }
    }
}

private struct IconButtonStyle: ButtonStyle {
    let kind: NLButtonKind

    func makeBody(configuration: Configuration) -> some View {
        Look(kind: kind, configuration: configuration)
    }

    private struct Look: View {
        let kind: NLButtonKind
        let configuration: Configuration
        @Environment(\.nlTheme) private var theme
        @Environment(\.nlSurface) private var surface
        @Environment(\.isEnabled) private var isEnabled

        var body: some View {
            let ink = theme.ink(surface)
            let shape = RoundedRectangle(cornerRadius: min(theme.shape.button, 100), style: .continuous)
            let color = switch kind {
            case _ where !isEnabled: ink.text.opacity(theme.unavailable)
            case .primary: theme.colors.onPrimary
            case .danger: theme.colors.onDanger
            case .secondary, .outline: ink.onTile
            case .plain: ink.secondary
            }
            configuration.label
                .foregroundStyle(color)
                .frame(minWidth: NLSpace.target, minHeight: NLSpace.target)
                .background {
                    switch kind {
                    case .primary where isEnabled: shape.fill(theme.colors.primary)
                    case .danger where isEnabled: shape.fill(theme.colors.danger)
                    case .secondary where isEnabled: shape.fill(ink.tile)
                    case .plain: Color.clear
                    default: shape.strokeBorder(isEnabled ? ink.outline : ink.line, lineWidth: 1)
                    }
                }
                .overlay { shape.fill(color.opacity(configuration.isPressed ? 0.12 : 0)) }
                .modifier(PressEffect(pressed: configuration.isPressed))
                .contentShape(.rect)
        }
    }
}

extension View {
    /// Apple's `PasteButton` in the look, as far as Apple lets it be changed.
    public func nlPasteButton() -> some View {
        modifier(PasteButtonLook())
    }
}

private struct PasteButtonLook: ViewModifier {
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        content
            .tint(theme.roles.paste.color)
            .buttonBorderShape(theme.isGraphite ? .roundedRectangle(radius: theme.shape.button) : .capsule)
            .controlSize(.large)
    }
}
