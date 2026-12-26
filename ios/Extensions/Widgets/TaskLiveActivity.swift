// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import ActivityKit
import NectarlinkDesign
import NectarlinkShared
import SwiftUI
import WidgetKit

/// A PC's running command on the Lock Screen and in the Dynamic Island.
struct TaskLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: TaskAttributes.self) { context in
            Card(context: context).nlWidgetTheme(AppGroup.appearance())
        } dynamicIsland: { context in
            let phase = context.state.shown(isStale: context.isStale)
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Image(systemName: TaskWords.symbol(phase)).font(.title2).padding(.leading, 4).accessibilityHidden(true)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    TaskClock(phase: phase).font(.title3).frame(maxWidth: 80, alignment: .trailing)
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(verbatim: context.attributes.title).font(.headline).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    Text(verbatim: TaskWords.state(phase, on: context.attributes.pcName))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
            } compactLeading: {
                Image(systemName: TaskWords.symbol(phase)).accessibilityLabel(Text(verbatim: context.attributes.title))
            } compactTrailing: {
                TaskClock(phase: phase).frame(maxWidth: 52)
            } minimal: {
                Image(systemName: TaskWords.symbol(phase)).accessibilityLabel(Text(verbatim: context.attributes.title))
            }
            .widgetURL(AppLink.pc(context.attributes.pc).url)
        }
    }

    private struct Card: View {
        let context: ActivityViewContext<TaskAttributes>
        @Environment(\.nlTheme) private var theme

        var body: some View {
            TaskActivityView(title: context.attributes.title, pcName: context.attributes.pcName, phase: context.state.shown(isStale: context.isStale))
                .activityBackgroundTint(theme.colors.card)
                .activitySystemActionForegroundColor(theme.colors.text)
                .widgetURL(AppLink.pc(context.attributes.pc).url)
        }
    }
}
