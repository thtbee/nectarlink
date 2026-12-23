// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI
import WidgetKit

@main
struct NectarLinkWidgets: WidgetBundle {
    var body: some Widget {
        OpenWidget()
    }
}

/// Opens the app.
struct OpenWidget: Widget {
    struct Now: TimelineEntry {
        let date = Date.now
    }

    struct Provider: TimelineProvider {
        func placeholder(in context: Context) -> Now { Now() }
        func getSnapshot(in context: Context, completion: @escaping (Now) -> Void) { completion(Now()) }
        func getTimeline(in context: Context, completion: @escaping (Timeline<Now>) -> Void) {
            completion(Timeline(entries: [Now()], policy: .never))
        }
    }

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "app.nectarlink.open", provider: Provider()) { _ in
            Image(systemName: "link")
                .containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("NectarLink")
        .supportedFamilies([.accessoryCircular])
    }
}
