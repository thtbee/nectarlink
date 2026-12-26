// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// What stands at the end of a row.
public enum NLRowAccessory: Sendable, Equatable {
    case none
    /// Opens another page.
    case forward
    /// Leaves the app: iOS Settings, a web page.
    case external
    /// Opens a menu.
    case choose
    /// The chosen one of several.
    case selected(Bool)
}

/// One line of a card: a name, what it says about it, its value and what it opens.
///
/// With an `action` it's a button. For a `NavigationLink` or a `Menu`, leave the action out and
/// give the link `.buttonStyle(NLRowStyle())`.
public struct NLRow: View {
    private let title: String
    private let subtitle: String?
    private let icon: NLIcon?
    private let value: String?
    private let accessory: NLRowAccessory
    private let isLoading: Bool
    private let isDanger: Bool
    private let error: String?
    private let action: (() -> Void)?

    /// - Parameters:
    ///   - isDanger: What it does can't be undone.
    ///   - error: What went wrong, under the row's words.
    public init(
        _ title: String, subtitle: String? = nil, icon: NLIcon? = nil, value: String? = nil,
        accessory: NLRowAccessory = .none, isLoading: Bool = false, isDanger: Bool = false, error: String? = nil,
        action: (() -> Void)? = nil
    ) {
        self.title = title
        self.subtitle = subtitle
        self.icon = icon
        self.value = value
        self.accessory = accessory
        self.isLoading = isLoading
        self.isDanger = isDanger
        self.error = error
        self.action = action
    }

    public var body: some View {
        if let action {
            Button(role: isDanger ? .destructive : nil, action: action) { line }
                .buttonStyle(NLRowStyle())
                .allowsHitTesting(!isLoading)
        } else {
            line
        }
    }

    private var line: some View {
        RowLine(title: title, subtitle: subtitle, icon: icon, value: value, isDanger: isDanger, error: error) {
            if isLoading {
                NLSpinner()
            } else {
                AccessoryView(accessory: accessory)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(accessory == .selected(true) ? .isSelected : [])
    }
}

/// A row with a switch.
public struct NLToggleRow: View {
    private let title: String
    private let subtitle: String?
    private let icon: NLIcon?
    private let isLoading: Bool
    private let error: String?
    @Binding private var isOn: Bool

    /// - Parameter isLoading: The change is on its way to the PC.
    public init(
        _ title: String, subtitle: String? = nil, icon: NLIcon? = nil, isOn: Binding<Bool>, isLoading: Bool = false,
        error: String? = nil
    ) {
        self.title = title
        self.subtitle = subtitle
        self.icon = icon
        _isOn = isOn
        self.isLoading = isLoading
        self.error = error
    }

    public var body: some View {
        RowLine(title: title, subtitle: subtitle, icon: icon, value: nil, isDanger: false, error: error) {
            HStack(spacing: NLSpace.xs) {
                if isLoading { NLSpinner() }
                Toggle(title, isOn: $isOn)
                    .labelsHidden()
                    .nlToggle()
                    .allowsHitTesting(!isLoading)
            }
        }
        .contentShape(.rect)
        .accessibilityElement(children: .ignore)
        .accessibilityRepresentation {
            Toggle(isOn: $isOn) {
                Text(verbatim: [title, subtitle, error].compactMap(\.self).joined(separator: ", "))
            }
            .disabled(isLoading)
        }
    }
}

/// A row with a slider under its name: the PC's volume.
public struct NLSliderRow: View {
    private let title: String
    private let icon: NLIcon?
    private let range: ClosedRange<Double>
    private let format: (Double) -> String
    private let onEnd: () -> Void
    @Binding private var value: Double
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.isEnabled) private var isEnabled

    /// - Parameters:
    ///   - format: The value in words, "40 %" unless given.
    ///   - onEnd: The finger let go.
    public init(
        _ title: String, icon: NLIcon? = nil, value: Binding<Double>, in range: ClosedRange<Double> = 0...1,
        format: @escaping (Double) -> String = { $0.formatted(.percent.precision(.fractionLength(0))) },
        onEnd: @escaping () -> Void = {}
    ) {
        self.title = title
        self.icon = icon
        _value = value
        self.range = range
        self.format = format
        self.onEnd = onEnd
    }

    public var body: some View {
        let ink = theme.ink(surface)
        VStack(alignment: .leading, spacing: NLSpace.xxs) {
            HStack(spacing: NLSpace.sm) {
                NLText(title, .callout).frame(maxWidth: .infinity, alignment: .leading)
                NLText(format(value), .callout).monospacedDigit().foregroundStyle(ink.secondary)
            }
            .accessibilityHidden(true)
            HStack(spacing: NLSpace.sm) {
                if let icon { NLRowIcon(icon).foregroundStyle(ink.secondary) }
                Slider(value: $value, in: range) { Text(verbatim: title) } onEditingChanged: { if !$0 { onEnd() } }
                    .tint(surface == .hero ? ink.text : theme.colors.primary)
                    .accessibilityValue(format(value))
                    .frame(minHeight: NLSpace.target)
            }
        }
        .foregroundStyle(ink.text)
        .opacity(isEnabled ? 1 : theme.unavailable)
        .padding(.horizontal, NLSpace.md)
        .padding(.top, NLSpace.sm)
        .padding(.bottom, NLSpace.xxs)
    }
}

/// A row's icon in a column of one width, so the names under each other line up.
struct NLRowIcon: View {
    private let icon: NLIcon
    @ScaledMetric(relativeTo: .body) private var width: CGFloat = 28

    init(_ icon: NLIcon) {
        self.icon = icon
    }

    var body: some View {
        NLIconView(icon).frame(width: min(width, 56))
    }
}

/// How a row answers a finger.
public struct NLRowStyle: ButtonStyle {
    public init() {}

    public func makeBody(configuration: Configuration) -> some View {
        Look(configuration: configuration)
    }

    private struct Look: View {
        let configuration: Configuration
        @Environment(\.nlTheme) private var theme
        @Environment(\.nlSurface) private var surface

        var body: some View {
            configuration.label
                .background(theme.ink(surface).tile.opacity(configuration.isPressed ? 1 : 0))
                .nlAnimation(.fade, value: configuration.isPressed)
                .contentShape(.rect)
        }
    }
}

/// The layout every row shares. At the largest text sizes what stood beside the name goes under it.
struct RowLine<Trailing: View>: View {
    let title: String
    let subtitle: String?
    let icon: NLIcon?
    let value: String?
    let isDanger: Bool
    let error: String?
    @ViewBuilder let trailing: Trailing
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let ink = theme.ink(surface)
        let strength = isEnabled ? 1 : theme.unavailable
        HStack(alignment: .center, spacing: NLSpace.sm) {
            if let icon, !typeSize.isAccessibilitySize {
                NLRowIcon(icon)
                    .foregroundStyle(isDanger ? ink.danger : ink.secondary)
                    .opacity(strength)
            }
            VStack(alignment: .leading, spacing: 2) {
                NLText(title, .body)
                    .foregroundStyle(isDanger ? ink.danger : ink.text)
                if let subtitle {
                    NLText(subtitle, .callout).foregroundStyle(ink.secondary)
                }
                if let value, typeSize.isAccessibilitySize {
                    NLText(value, .callout).foregroundStyle(ink.secondary)
                }
                if let error { NLErrorLine(error).padding(.top, 2) }
            }
            .opacity(strength)
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let value, !typeSize.isAccessibilitySize {
                NLText(value, .body)
                    .foregroundStyle(ink.secondary)
                    .opacity(strength)
                    .multilineTextAlignment(.trailing)
            }
            trailing
        }
        .padding(.horizontal, NLSpace.md)
        .padding(.vertical, NLSpace.sm)
        .frame(minHeight: 52)
        .contentShape(.rect)
    }
}

private struct AccessoryView: View {
    let accessory: NLRowAccessory
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        let ink = theme.ink(surface)
        Group {
            switch accessory {
            case .none: EmptyView()
            case .forward: NLIcon.forward.image.font(.footnote.weight(.semibold))
            case .external: NLIcon.open.image.font(.footnote.weight(.semibold))
            case .choose: NLIcon.choose.image.font(.footnote.weight(.semibold))
            case let .selected(chosen):
                NLIcon.check.image.font(.body.weight(.semibold))
                    .foregroundStyle(ink.accent)
                    .opacity(chosen ? 1 : 0)
            }
        }
        .foregroundStyle(ink.secondary)
        .opacity(isEnabled ? 1 : theme.unavailable)
        .accessibilityHidden(true)
    }
}
