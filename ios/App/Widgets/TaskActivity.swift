// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import ActivityKit
import Foundation
import NectarlinkDesign
import SwiftUI

/// A command a PC watches for the user (`nectarlink notify-when`), as a Live Activity.
struct TaskAttributes: ActivityAttributes {
    /// The app hears of the end only while it's connected. What it doesn't know, it doesn't say.
    enum Phase: Codable, Hashable, Sendable {
        case running(since: Date)
        /// It ran when the iPhone last heard of it.
        case unheard(since: Date, heard: Date)
        case ended(took: TimeInterval, exitCode: Int32)
    }

    struct ContentState: Codable, Hashable, Sendable {
        var phase: Phase
        /// When this was true.
        var heard: Date

        /// What to show once iOS calls it stale, because the app was stopped without a word.
        func shown(isStale: Bool) -> Phase {
            if isStale, case .running(let since) = phase { return .unheard(since: since, heard: heard) }
            return phase
        }
    }

    let pc: String
    let pcName: String
    /// The PC's ID for it.
    let task: String
    let title: String
}

enum TaskWords {
    /// "4 min, 12 s", as long as it took.
    static func took(_ seconds: TimeInterval) -> String {
        let whole = Duration.seconds(max(seconds.rounded(), 0))
        return seconds < 3600
            ? whole.formatted(.units(allowed: [.minutes, .seconds], width: .abbreviated))
            : whole.formatted(.units(allowed: [.hours, .minutes], width: .abbreviated))
    }

    static func state(_ phase: TaskAttributes.Phase, on pc: String) -> String {
        switch phase {
        case .running: String(localized: "task.running", defaultValue: "Running on \(pc)")
        case .unheard(_, let heard):
            String(localized: "task.unheard", defaultValue: "Still running on \(pc) at \(heard.formatted(date: .omitted, time: .shortened)). Open NectarLink to see if it's done.")
        case .ended(let took, 0): String(localized: "task.done", defaultValue: "Done on \(pc) after \(Self.took(took))")
        case .ended(let took, _): String(localized: "task.failed", defaultValue: "Failed on \(pc) after \(Self.took(took))")
        }
    }

    static func symbol(_ phase: TaskAttributes.Phase) -> String {
        switch phase {
        case .running, .unheard: "terminal"
        case .ended(_, 0): "checkmark"
        case .ended: "exclamationmark.triangle"
        }
    }
}

/// The time it has been running, or how long it took.
struct TaskClock: View {
    let phase: TaskAttributes.Phase

    var body: some View {
        Group {
            switch phase {
            case .running(let since): Text(since, style: .timer).multilineTextAlignment(.trailing)
            case .unheard: EmptyView()
            case .ended(let took, _): Text(verbatim: TaskWords.took(took))
            }
        }
        .monospacedDigit()
        // Rather smaller than broken in two.
        .lineLimit(1)
        .minimumScaleFactor(0.5)
    }
}

/// On the Lock Screen, and as a banner on an iPhone without a Dynamic Island.
struct TaskActivityView: View {
    let title: String
    let pcName: String
    let phase: TaskAttributes.Phase
    @Environment(\.nlTheme) private var theme

    var body: some View {
        HStack(alignment: .center, spacing: NLSpace.sm) {
            Image(systemName: TaskWords.symbol(phase))
                .font(.title3)
                .foregroundStyle(isFailed ? theme.colors.warning : theme.colors.primary)
                .frame(minWidth: 28)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                NLText(title, .headline).foregroundStyle(theme.colors.text).lineLimit(2)
                NLText(TaskWords.state(phase, on: pcName), .footnote).foregroundStyle(theme.colors.textSecondary)
            }
            .layoutPriority(1)
            Spacer(minLength: 0)
            if case .running = phase {
                TaskClock(phase: phase)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(theme.colors.text)
                    .frame(minWidth: 64, maxWidth: 96, alignment: .trailing)
            }
        }
        .padding(NLSpace.md)
        .widgetTextSize()
        .accessibilityElement(children: .combine)
    }

    private var isFailed: Bool {
        if case .ended(_, let code) = phase { code != 0 } else { false }
    }
}
