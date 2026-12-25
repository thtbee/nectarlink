// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents
import NectarlinkDesign
import NectarlinkShared
import SwiftUI
import WidgetKit

/// "5 minutes ago", kept right by iOS itself between two updates of the widget.
struct SeenText: View {
    let seen: Date

    var body: some View {
        Text(.currentDate, format: .reference(to: seen, allowedFields: [.year, .month, .week, .day, .hour, .minute], maxFieldCount: 1))
    }
}

extension View {
    /// A widget can't grow with its text, so the text stops where words would be cut. VoiceOver
    /// says everything at any size.
    func widgetTextSize() -> some View { dynamicTypeSize(...DynamicTypeSize.xxLarge) }
}

/// A PC on the Home Screen and the Lock Screen.
struct PCWidgetView: View {
    let entry: PCEntry
    let family: WidgetFamily
    @Environment(\.nlTheme) private var theme

    var body: some View {
        Group {
            switch family {
            case .accessoryInline: inline
            case .accessoryCircular: circular
            case .accessoryRectangular: rectangular
            case .systemMedium: medium
            default: small
            }
        }
        .widgetTextSize()
    }

    // MARK: Home Screen

    private var small: some View {
        Group {
            if let pc = entry.pc { about(pc) } else { WidgetNothing() }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }

    private var medium: some View {
        Group {
            if let pc = entry.pc {
                HStack(spacing: NLSpace.md) {
                    about(pc).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                    actions(pc)
                }
            } else {
                WidgetNothing().frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            }
        }
    }

    private func about(_ pc: PCFacts) -> some View {
        VStack(alignment: .leading, spacing: NLSpace.xxs) {
            HStack(alignment: .center) {
                Image(systemName: pc.isLaptop ? "laptopcomputer" : "desktopcomputer")
                    .font(.title3)
                    .foregroundStyle(theme.colors.primary)
                    .widgetAccentable()
                    .accessibilityHidden(true)
                Spacer(minLength: NLSpace.xs)
                if let level = pc.battery { WidgetBattery(level: level, isCharging: pc.isCharging) }
            }
            Spacer(minLength: 0)
            NLText(pc.name, .headline)
                .foregroundStyle(theme.colors.text)
                .lineLimit(2)
                .minimumScaleFactor(0.8)
            state(pc)
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private func state(_ pc: PCFacts) -> some View {
        if let note = entry.note {
            NLText(note, .caption)
                .foregroundStyle(theme.colors.text)
                .lineLimit(3)
        } else if let seen = pc.seen {
            VStack(alignment: .leading, spacing: 0) {
                NLText(String(localized: "widget.seen", defaultValue: "Last connected"), .caption)
                SeenText(seen: seen).font(.caption)
            }
            .foregroundStyle(theme.colors.textSecondary)
            .lineLimit(1)
            .minimumScaleFactor(0.8)
        } else {
            NLText(String(localized: "widget.never", defaultValue: "Not connected yet"), .caption)
                .foregroundStyle(theme.colors.textSecondary)
        }
    }

    private func actions(_ pc: PCFacts) -> some View {
        let entity = PCEntity(id: pc.id, name: pc.name)
        return VStack(spacing: NLSpace.xs) {
            WidgetAction(LocalizedStringResource("intent.lock", defaultValue: "Lock PC"), symbol: "lock", intent: LockPC(pc: entity))
            if pc.canWake {
                WidgetAction(LocalizedStringResource("intent.wake", defaultValue: "Wake PC"), symbol: "power", intent: WakePC(pc: entity))
            }
            WidgetAction(
                LocalizedStringResource("intent.ring", defaultValue: "Ring PC"), symbol: "bell.and.waves.left.and.right", intent: RingPC(pc: entity)
            )
        }
    }

    // MARK: Lock Screen

    @ViewBuilder private var inline: some View {
        if let pc = entry.pc, let seen = pc.seen {
            ViewThatFits {
                Label {
                    Text(verbatim: "\(pc.name) · ") + Text(.currentDate, format: .reference(to: seen, allowedFields: [.year, .month, .week, .day, .hour, .minute], maxFieldCount: 1))
                } icon: { Image(systemName: "desktopcomputer") }
                SeenText(seen: seen)
            }
        } else {
            Label {
                Text(verbatim: entry.pc?.name ?? "NectarLink")
            } icon: { Image(systemName: "desktopcomputer") }
        }
    }

    private var circular: some View {
        ZStack {
            AccessoryWidgetBackground()
            VStack(spacing: 1) {
                Image(systemName: entry.pc?.isLaptop == true ? "laptopcomputer" : "desktopcomputer")
                    .font(.body)
                    .widgetAccentable()
                if let seen = entry.pc?.seen {
                    Text(.currentDate, format: .offset(to: seen, allowedFields: [.year, .month, .day, .hour, .minute], maxFieldCount: 1, sign: .never))
                        .font(.caption2)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .padding(.horizontal, 4)
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: entry.pc?.name ?? "NectarLink"))
        .accessibilityValue(entry.pc?.seen.map { Text(.currentDate, format: .reference(to: $0, allowedFields: [.year, .month, .week, .day, .hour, .minute], maxFieldCount: 1)) } ?? Text(verbatim: ""))
    }

    private var rectangular: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let pc = entry.pc {
                Label { Text(verbatim: pc.name) } icon: { Image(systemName: pc.isLaptop ? "laptopcomputer" : "desktopcomputer") }
                    .font(.headline)
                    .widgetAccentable()
                    .lineLimit(1)
                if let seen = pc.seen {
                    Text(LocalizedStringResource("widget.seen", defaultValue: "Last connected"))
                    SeenText(seen: seen)
                } else {
                    Text(LocalizedStringResource("widget.never", defaultValue: "Not connected yet"))
                }
            } else {
                Text(verbatim: "NectarLink").font(.headline).widgetAccentable()
                Text(LocalizedStringResource("widget.nothing", defaultValue: "Open NectarLink to pair your PC."))
            }
        }
        .font(.caption)
        .minimumScaleFactor(0.8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

/// Nothing to show: no PC, or the app never ran since the iPhone restarted.
struct WidgetNothing: View {
    @Environment(\.nlTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: NLSpace.xs) {
            Image(systemName: "desktopcomputer")
                .font(.title3)
                .foregroundStyle(theme.colors.primary)
                .widgetAccentable()
                .accessibilityHidden(true)
            Spacer(minLength: 0)
            NLText(String(localized: "widget.nothing", defaultValue: "Open NectarLink to pair your PC."), .callout)
                .foregroundStyle(theme.colors.text)
                .minimumScaleFactor(0.8)
        }
    }
}

private struct WidgetBattery: View {
    let level: Int
    let isCharging: Bool
    @Environment(\.nlTheme) private var theme

    var body: some View {
        HStack(spacing: 2) {
            if isCharging { Image(systemName: "bolt.fill").imageScale(.small).accessibilityHidden(true) }
            Text(Double(level) / 100, format: .percent)
        }
        .font(.caption)
        .foregroundStyle(theme.colors.textSecondary)
    }
}

/// A button that does something on the PC without opening the app.
private struct WidgetAction<Intent: AppIntent>: View {
    private let label: LocalizedStringResource
    private let symbol: String
    private let intent: Intent
    @Environment(\.nlTheme) private var theme

    init(_ label: LocalizedStringResource, symbol: String, intent: Intent) {
        self.label = label
        self.symbol = symbol
        self.intent = intent
    }

    var body: some View {
        Button(intent: intent) {
            Image(systemName: symbol)
                .font(.body.weight(.medium))
                .frame(width: 44)
                .frame(maxHeight: .infinity)
                .foregroundStyle(theme.colors.onTile)
                .background(theme.colors.tile, in: .rect(cornerRadius: min(theme.shape.tile, 16), style: .continuous))
                .widgetAccentable()
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(label))
    }
}
