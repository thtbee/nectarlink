// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents
import NectarlinkDesign
import NectarlinkShared
import SwiftUI
import WidgetKit

// Widgets for the Home Screen and the Lock Screen. What they show is the snapshot the app
// wrote last, with its age: an extension can't reach a PC.

/// Which PC the widget is about.
struct ChooseWidgetPC: WidgetConfigurationIntent {
    static let title = LocalizedStringResource("control.choose_pc", defaultValue: "Choose a PC")

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?
}

/// Which tiles the widget has. None chosen are the first ones of the Deck.
struct ChooseWidgetTiles: WidgetConfigurationIntent {
    static let title = LocalizedStringResource("widget.choose_tiles", defaultValue: "Choose Deck tiles")

    @Parameter(
        title: LocalizedStringResource("widget.tiles", defaultValue: "Tiles"),
        size: [.systemSmall: 4, .systemMedium: 8, .systemLarge: 16, .accessoryCircular: 1]
    )
    var tiles: [DeckTileEntity]?
}

private func note(_ controls: [String]) -> String? {
    guard let group = AppGroup.container else { return nil }
    return controls.lazy.compactMap { ControlNotes(group: group).read(control: $0) }.first
}

struct PCWidgetProvider: AppIntentTimelineProvider {
    func placeholder(in _: Context) -> PCEntry { WidgetSamples.pc }

    func snapshot(for configuration: ChooseWidgetPC, in context: Context) async -> PCEntry {
        let now = PCEntry.timeline(.read(), chosen: configuration.pc?.id, note: nil, now: .now).first
        // The gallery shows what one looks like, also before a PC is paired.
        if context.isPreview, now?.pc == nil { return WidgetSamples.pc }
        return now ?? WidgetSamples.pc
    }

    func timeline(for configuration: ChooseWidgetPC, in _: Context) async -> Timeline<PCEntry> {
        // The app says when there's something new.
        Timeline(entries: PCEntry.timeline(.read(), chosen: configuration.pc?.id, note: note(["lock", "wake", "ring"]), now: .now), policy: .never)
    }
}

struct DeckWidgetProvider: AppIntentTimelineProvider {
    func placeholder(in context: Context) -> DeckEntry { WidgetSamples.deck(context.family.tileRoom) }

    func snapshot(for configuration: ChooseWidgetTiles, in context: Context) async -> DeckEntry {
        let now = entries(configuration, context.family, note: nil).first
        if context.isPreview, now?.tiles.isEmpty != false { return WidgetSamples.deck(context.family.tileRoom) }
        return now ?? WidgetSamples.deck(context.family.tileRoom)
    }

    func timeline(for configuration: ChooseWidgetTiles, in context: Context) async -> Timeline<DeckEntry> {
        Timeline(entries: entries(configuration, context.family, note: note(["tile"])), policy: .never)
    }

    private func entries(_ configuration: ChooseWidgetTiles, _ family: WidgetFamily, note: String?) -> [DeckEntry] {
        DeckEntry.timeline(.read(), chosen: (configuration.tiles ?? []).map(\.id), room: family.tileRoom, note: note, now: .now)
    }
}

/// The app's look around a widget.
private struct Look<Content: View>: View {
    @ViewBuilder let content: Content
    @Environment(\.widgetFamily) private var family

    var body: some View {
        content
            .containerBackground(for: .widget) { if !family.isAccessory { Page() } }
            .nlWidgetTheme(AppGroup.appearance())
    }

    private struct Page: View {
        @Environment(\.nlTheme) private var theme
        var body: some View { theme.colors.page }
    }
}

private extension WidgetFamily {
    var isAccessory: Bool { [.accessoryCircular, .accessoryInline, .accessoryRectangular].contains(self) }
}

struct PCWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: WidgetKinds.pc, intent: ChooseWidgetPC.self, provider: PCWidgetProvider()) { entry in
            Look { Shown(entry: entry) }
                .widgetURL((entry.pc.map { AppLink.pc($0.id) } ?? .pair).url)
        }
        .configurationDisplayName(LocalizedStringResource("widget.pc", defaultValue: "Your PC"))
        .description(LocalizedStringResource("widget.pc_about", defaultValue: "When your PC was connected last. Lock, wake or ring it."))
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular, .accessoryRectangular, .accessoryInline])
    }

    private struct Shown: View {
        let entry: PCEntry
        @Environment(\.widgetFamily) private var family
        var body: some View { PCWidgetView(entry: entry, family: family) }
    }
}

struct DeckWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: WidgetKinds.deck, intent: ChooseWidgetTiles.self, provider: DeckWidgetProvider()) { entry in
            Look { Shown(entry: entry) }
                .widgetURL((entry.pc.map { AppLink.deck($0.id) } ?? .pair).url)
        }
        .configurationDisplayName(LocalizedStringResource("widget.deck", defaultValue: "Deck"))
        .description(LocalizedStringResource("widget.deck_about", defaultValue: "Tiles of your Deck, without opening NectarLink."))
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge, .accessoryCircular])
    }

    private struct Shown: View {
        let entry: DeckEntry
        @Environment(\.widgetFamily) private var family
        var body: some View { DeckWidgetView(entry: entry, family: family) }
    }
}
