// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

public enum NLProgressState: Sendable, Equatable {
    case running, paused, failed, done
}

/// A bar that fills. Without a value it says only that something is going on.
public struct NLProgressBar: View {
    private let value: Double?
    private let state: NLProgressState
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.nlHoldsStill) private var holdsStill

    /// - Parameter value: 0 to 1, or nil while nobody knows how much there is.
    public init(_ value: Double?, state: NLProgressState = .running) {
        self.value = value.map { min(max($0, 0), 1) }
        self.state = state
    }

    public var body: some View {
        let ink = theme.ink(surface)
        let shape = RoundedRectangle(cornerRadius: theme.isGraphite ? 1 : 3, style: .continuous)
        let color = switch state {
        case .running, .done: surface == .hero ? ink.text : theme.colors.primary
        case .paused: ink.outline
        case .failed: ink.danger
        }
        GeometryReader { space in
            ZStack(alignment: .leading) {
                shape.fill(ink.tile)
                if theme.moreContrast { shape.strokeBorder(ink.outline, lineWidth: 1) }
                if let value = state == .done ? 1 : value {
                    shape.fill(color).frame(width: space.size.width * value)
                } else if reduceMotion || holdsStill || state != .running {
                    shape.fill(color.opacity(0.5))
                } else {
                    shape.fill(color)
                        .frame(width: space.size.width * 0.35)
                        .phaseAnimator([-0.35, 1.0]) { bar, place in
                            bar.offset(x: space.size.width * place)
                        } animation: { $0 > 0 ? .easeInOut(duration: 1.3) : nil }
                }
            }
            .clipShape(shape)
        }
        .frame(height: 6)
        .nlAnimation(.gentle, value: value)
        .accessibilityRepresentation {
            if let value { ProgressView(value: value) } else { ProgressView() }
        }
    }
}

/// Something on its way: its name, what it's doing, a bar, and one button (Cancel, Try again).
public struct NLProgressRow: View {
    private let title: String
    private let detail: String
    private let icon: NLIcon
    private let value: Double?
    private let state: NLProgressState
    private let buttonIcon: NLIcon?
    private let buttonLabel: String
    private let action: () -> Void
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.dynamicTypeSize) private var typeSize

    /// - Parameters:
    ///   - detail: "3 of 12, 40 MB of 210 MB", or why it stopped.
    ///   - button: Its icon, and what it does in words.
    public init(
        _ title: String, detail: String, icon: NLIcon, value: Double?, state: NLProgressState = .running,
        button: (icon: NLIcon, label: String)? = nil, action: @escaping () -> Void = {}
    ) {
        self.title = title
        self.detail = detail
        self.icon = icon
        self.value = value
        self.state = state
        buttonIcon = button?.icon
        buttonLabel = button?.label ?? ""
        self.action = action
    }

    public var body: some View {
        let ink = theme.ink(surface)
        HStack(spacing: NLSpace.sm) {
            if !typeSize.isAccessibilitySize { NLRowIcon(icon).foregroundStyle(ink.secondary) }
            VStack(alignment: .leading, spacing: 6) {
                NLText(title, .body).lineLimit(typeSize.isAccessibilitySize ? 4 : 2).truncationMode(.middle)
                // A full red bar would look finished.
                if state != .failed { NLProgressBar(value, state: state) }
                if state == .failed {
                    NLErrorLine(detail)
                } else {
                    NLText(detail, .footnote).monospacedDigit().foregroundStyle(ink.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            if let buttonIcon { NLIconButton(buttonIcon, label: buttonLabel, action: action) }
        }
        .foregroundStyle(ink.text)
        .padding(.leading, NLSpace.md)
        .padding(.trailing, buttonIcon == nil ? NLSpace.md : NLSpace.xxs)
        .padding(.vertical, NLSpace.sm)
    }
}
