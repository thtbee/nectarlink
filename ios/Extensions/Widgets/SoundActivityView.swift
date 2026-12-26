// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import ActivityKit
import NectarlinkDesign
import SwiftUI
import WidgetKit

/// The microphone or the recorder on the lock screen and in the Dynamic Island, with Stop.
struct SoundActivityWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: SoundActivity.self) { context in
            HStack(spacing: NLSpace.sm) {
                icon(context.attributes.kind).font(.title2).foregroundStyle(.tint)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title(context.attributes)).font(.headline).lineLimit(2)
                    time(context.state).font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                buttons(context)
            }
            .padding(NLSpace.md)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) { icon(context.attributes.kind).font(.title2).padding(.leading, NLSpace.xs) }
                DynamicIslandExpandedRegion(.trailing) { time(context.state).font(.headline.monospacedDigit()).padding(.trailing, NLSpace.xs) }
                DynamicIslandExpandedRegion(.center) { Text(title(context.attributes)).font(.headline).lineLimit(1) }
                DynamicIslandExpandedRegion(.bottom) { buttons(context) }
            } compactLeading: {
                icon(context.attributes.kind)
            } compactTrailing: {
                time(context.state).monospacedDigit().frame(maxWidth: 56)
            } minimal: {
                icon(context.attributes.kind)
            }
        }
    }

    private func icon(_ kind: SoundActivity.Kind) -> Image { (kind == .recorder ? NLIcon.recording : .mic).image }

    private func title(_ about: SoundActivity) -> String {
        switch about.kind {
        case .microphone: String(localized: "mic.on", defaultValue: "\(about.pcName) hears your microphone")
        case .recorder: String(localized: "recorder.for", defaultValue: "Recording for \(about.pcName)")
        }
    }

    @ViewBuilder private func time(_ state: SoundActivity.ContentState) -> some View {
        if state.isInterrupted {
            Text(String(localized: "sound.interrupted", defaultValue: "A call or another app has the microphone."))
        } else if let since = state.since {
            Text(since, style: .timer)
        } else {
            Text(verbatim: Duration.seconds(state.seconds).formatted(.time(pattern: .minuteSecond)) + " · " + String(localized: "recorder.paused", defaultValue: "Paused"))
        }
    }

    private func buttons(_ context: ActivityViewContext<SoundActivity>) -> some View {
        HStack(spacing: NLSpace.xs) {
            if context.attributes.kind == .recorder {
                Button(intent: PauseRecording()) { (context.state.since == nil ? NLIcon.play : .pause).image }
                    .accessibilityLabel(context.state.since == nil ? String(localized: "recorder.go_on", defaultValue: "Go on") : String(localized: "playing.pause", defaultValue: "Pause"))
            }
            Button(intent: StopSound(context.attributes.kind)) { Text(String(localized: "mirror.stop", defaultValue: "Stop")) }
                .tint(.red)
        }
        .buttonStyle(.bordered)
    }
}
