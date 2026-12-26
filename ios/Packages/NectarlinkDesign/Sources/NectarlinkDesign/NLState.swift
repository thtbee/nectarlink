// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// The three states a PC has on the phone.
public enum NLLinkState: String, CaseIterable, Sendable {
    case connected, connecting, offline

    /// "Connected", "Connecting…" or "Offline".
    public var text: String {
        switch self {
        case .connected: NLWords.connected
        case .connecting: NLWords.connecting
        case .offline: NLWords.offline
        }
    }
}

/// A PC's state: a dot and the word, with what else there is to say ("Wi-Fi · 4 ms").
/// The dot is filled, half or empty, so it never depends on the color alone. Never green.
public struct NLStateLine: View {
    private let state: NLLinkState
    private let detail: String?
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface

    public init(_ state: NLLinkState, detail: String? = nil) {
        self.state = state
        self.detail = detail
    }

    public var body: some View {
        let ink = theme.ink(surface)
        HStack(alignment: .firstTextBaseline, spacing: NLSpace.xs) {
            NLStateDot(state).alignmentGuide(.firstTextBaseline) { $0[.bottom] }
            NLText(detail.map { "\(state.text) · \($0)" } ?? state.text, .label, isName: true)
                .foregroundStyle(state == .offline ? ink.secondary : ink.text)
        }
        .accessibilityElement(children: .combine)
        .nlAnimation(.fade, value: state)
    }
}

/// Only the dot, beside a name whose row says the state in words elsewhere.
public struct NLStateDot: View {
    private let state: NLLinkState
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.nlHoldsStill) private var holdsStill
    @ScaledMetric(relativeTo: .footnote) private var size: CGFloat = 9

    public init(_ state: NLLinkState) {
        self.state = state
    }

    public var body: some View {
        let ink = theme.ink(surface)
        let color = surface == .hero ? theme.colors.primary : ink.accent
        ZStack {
            switch state {
            case .connected:
                Circle().fill(color)
            case .connecting where reduceMotion || holdsStill:
                Circle().strokeBorder(color, lineWidth: 1.5)
                Circle().trim(from: 0, to: 0.5).fill(color).rotationEffect(.degrees(90))
            case .connecting:
                Circle().fill(color)
                    .phaseAnimator([1.0, 0.25]) { dot, strength in
                        dot.opacity(strength)
                    } animation: { _ in .easeInOut(duration: 0.8) }
            case .offline:
                Circle().strokeBorder(ink.outline, lineWidth: 1.5)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// A small spinner in the color of the words around it.
public struct NLSpinner: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.nlHoldsStill) private var holdsStill
    @ScaledMetric(relativeTo: .body) private var size: CGFloat = 18
    @State private var turning = false

    public init() {}

    public var body: some View {
        Circle()
            .trim(from: 0, to: 0.72)
            .stroke(style: StrokeStyle(lineWidth: 2, lineCap: .round))
            .padding(1)
            .frame(width: min(size, 28), height: min(size, 28))
            .rotationEffect(.degrees(turning && !reduceMotion ? 360 : 0))
            .opacity(reduceMotion && turning ? 0.4 : 1)
            .animation(
                reduceMotion
                    ? .easeInOut(duration: 0.9).repeatForever()
                    : .linear(duration: 0.9).repeatForever(autoreverses: false),
                value: turning
            )
            .onAppear { turning = !holdsStill }
            .accessibilityElement()
            .accessibilityLabel(NLWords.loading)
            .accessibilityAddTraits(.isStaticText)
    }
}

/// A PC's or the phone's charge: "82 %", with a bolt while charging.
public struct NLBattery: View {
    private let level: Int
    private let charging: Bool
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface

    public init(level: Int, charging: Bool) {
        self.level = min(max(level, 0), 100)
        self.charging = charging
    }

    private var symbol: String {
        if charging { return "battery.100percent.bolt" }
        return switch level {
        case ..<13: "battery.0percent"
        case ..<38: "battery.25percent"
        case ..<63: "battery.50percent"
        case ..<88: "battery.75percent"
        default: "battery.100percent"
        }
    }

    public var body: some View {
        let ink = theme.ink(surface)
        let percent = (Double(level) / 100).formatted(.percent.precision(.fractionLength(0)))
        HStack(spacing: NLSpace.xxs) {
            Image(systemName: symbol)
                .font(.footnote)
                .accessibilityHidden(true)
            NLText(percent, .label).fixedSize()
        }
        .foregroundStyle(level <= 15 && !charging ? ink.danger : ink.secondary)
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isStaticText)
        .accessibilityLabel(String(localized: "state.battery", defaultValue: "Battery"))
        .accessibilityValue(charging ? "\(percent), \(NLWords.charging)" : percent)
    }
}

/// A chip that says something about what it stands by: "New", "Off in iPhone Settings".
public struct NLBadge: View {
    public enum Kind: Sendable { case quiet, accent, warning, danger }

    private let text: String
    private let kind: Kind
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface

    public init(_ text: String, kind: Kind = .quiet) {
        self.text = text
        self.kind = kind
    }

    public var body: some View {
        let ink = theme.ink(surface)
        let shape = RoundedRectangle(cornerRadius: min(theme.shape.button, 24), style: .continuous)
        let words = switch kind {
        case .quiet: ink.onTile
        case .accent: theme.colors.onPrimary
        case .warning: ink.warning
        case .danger: ink.danger
        }
        NLText(text, .label)
            .foregroundStyle(words)
            .padding(.horizontal, 10)
            .padding(.vertical, NLSpace.xxs)
            .background {
                switch kind {
                case .quiet: shape.fill(ink.tile)
                case .accent: shape.fill(theme.colors.primary)
                case .warning: shape.strokeBorder(ink.warning, lineWidth: 1)
                case .danger: shape.strokeBorder(ink.danger, lineWidth: 1)
                }
            }
    }
}
