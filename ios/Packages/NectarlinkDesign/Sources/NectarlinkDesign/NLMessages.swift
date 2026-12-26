// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// A screen or a card with nothing in it yet: what will be here, and what to do about it.
public struct NLEmpty<Actions: View>: View {
    private let icon: NLIcon
    private let title: String
    private let message: String?
    private let actions: Actions
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface

    public init(
        _ title: String, message: String? = nil, icon: NLIcon, @ViewBuilder actions: () -> Actions
    ) {
        self.title = title
        self.message = message
        self.icon = icon
        self.actions = actions()
    }

    public var body: some View {
        let ink = theme.ink(surface)
        VStack(spacing: NLSpace.md) {
            NLIconView(icon, .huge)
                .foregroundStyle(ink.secondary)
                .padding(.bottom, NLSpace.xxs)
            VStack(spacing: NLSpace.xs) {
                NLText(title, .title)
                    .foregroundStyle(ink.text)
                    .accessibilityAddTraits(.isHeader)
                if let message { NLText(message, .body).foregroundStyle(ink.secondary) }
            }
            .multilineTextAlignment(.center)
            VStack(spacing: NLSpace.xs) { actions }
        }
        .frame(maxWidth: 420)
        .frame(maxWidth: .infinity)
        .padding(.horizontal, NLSpace.lg)
        .padding(.vertical, NLSpace.xl)
    }
}

extension NLEmpty where Actions == EmptyView {
    public init(_ title: String, message: String? = nil, icon: NLIcon) {
        self.init(title, message: message, icon: icon) { EmptyView() }
    }
}

/// What went wrong, under what it went wrong with.
public struct NLErrorLine: View {
    private let text: String
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface

    public init(_ text: String) {
        self.text = text
    }

    public var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: NLSpace.xxs) {
            NLIcon.error.image.font(.footnote.weight(.semibold)).accessibilityHidden(true)
            NLText(text, .footnote)
        }
        .foregroundStyle(theme.ink(surface).danger)
        .accessibilityElement(children: .combine)
    }
}

/// A line on a page about something to know or to fix, with one button or two.
public struct NLNotice: View {
    public enum Kind: Sendable { case info, done, warning, error }

    private let text: String
    private let kind: Kind
    private let button: String?
    private let secondButton: String?
    private let action: () -> Void
    private let second: () -> Void
    @Environment(\.nlTheme) private var theme

    public init(
        _ text: String, kind: Kind = .info, button: String? = nil, secondButton: String? = nil,
        action: @escaping () -> Void = {}, second: @escaping () -> Void = {}
    ) {
        self.text = text
        self.kind = kind
        self.button = button
        self.secondButton = secondButton
        self.action = action
        self.second = second
    }

    public var body: some View {
        let ink = theme.ink(.card)
        VStack(alignment: .leading, spacing: NLSpace.sm) {
            HStack(alignment: .firstTextBaseline, spacing: NLSpace.sm) {
                Group {
                    switch kind {
                    case .info: NLIcon.about.image.foregroundStyle(ink.accent)
                    case .done: NLIcon.check.image.foregroundStyle(ink.accent)
                    case .warning: NLIcon.warning.image.foregroundStyle(ink.warning)
                    case .error: NLIcon.error.image.foregroundStyle(ink.danger)
                    }
                }
                .font(.body.weight(.semibold))
                .accessibilityHidden(true)
                NLText(text, .callout).frame(maxWidth: .infinity, alignment: .leading)
            }
            if let button {
                // Side by side when they fit, else one under the other.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: NLSpace.xs) { buttons(button) }
                    VStack(alignment: .leading, spacing: NLSpace.xs) { buttons(button) }
                }
            }
        }
        .padding(NLSpace.md)
        .nlCardBackground()
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder private func buttons(_ button: String) -> some View {
        NLButton(button, kind: .secondary, size: .compact, action: action)
        if let secondButton { NLButton(secondButton, kind: .plain, size: .compact, action: second) }
    }
}

/// A short message over the screen that goes by itself ("Sent to Studio PC").
public struct NLMessage: Identifiable, Equatable, Sendable {
    public let id: UUID
    public let text: String
    public let isError: Bool

    public init(_ text: String, isError: Bool = false) {
        id = UUID()
        self.text = text
        self.isError = isError
    }
}

extension View {
    /// Shows `message` over the bottom of the screen for a few seconds, then sets it to nil.
    /// VoiceOver reads it out.
    public func nlToast(_ message: Binding<NLMessage?>) -> some View {
        modifier(ToastModifier(message: message))
    }
}

private struct ToastModifier: ViewModifier {
    @Binding var message: NLMessage?
    @Environment(\.nlTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .bottom) {
                if let message {
                    toast(message)
                        .id(message.id)
                        .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                }
            }
            .nlAnimation(.standard, value: message)
            .task(id: message?.id) {
                guard let shown = message else { return }
                AccessibilityNotification.Announcement(shown.text).post()
                // Longer for a longer text, and for someone who has it read out.
                let seconds = min(max(3, Double(shown.text.count) / 15), 8) * (voiceOver ? 2 : 1)
                try? await Task.sleep(for: .seconds(seconds))
                if !Task.isCancelled, message?.id == shown.id { message = nil }
            }
    }

    private func toast(_ message: NLMessage) -> some View {
        let shape = RoundedRectangle(cornerRadius: theme.isGraphite ? theme.shape.card : 26, style: .continuous)
        return HStack(alignment: .firstTextBaseline, spacing: NLSpace.xs) {
            if message.isError { NLIcon.error.image.font(.callout.weight(.semibold)).accessibilityHidden(true) }
            NLText(message.text, .callout)
        }
        .foregroundStyle(theme.colors.page)
        .padding(.horizontal, NLSpace.lg - 4)
        .padding(.vertical, NLSpace.sm + 2)
        .background(theme.colors.text, in: shape)
        .padding(.horizontal, NLSpace.page)
        .padding(.bottom, NLSpace.sm)
        .onTapGesture { self.message = nil }
        .accessibilityAddTraits(.isStaticText)
    }
}
