// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import NectarlinkDesign
import NectarlinkShared
import SwiftUI
import WidgetKit

/// The widgets at the sizes iOS gives them, for pictures: nothing but iOS can put them on a
/// Home Screen. `-nl-ui-open widgets`.
struct WidgetGallery: View {
    let appearance: NLAppearance

    static var isAsked: Bool { ScreenStates.value(after: "-nl-ui-open") == "widgets" }

    private static let tasks: [TaskAttributes.Phase] = [
        .running(since: .now.addingTimeInterval(-252)), .unheard(since: .now.addingTimeInterval(-900), heard: .now.addingTimeInterval(-600)),
        .ended(took: 252, exitCode: 0), .ended(took: 31, exitCode: 101),
    ]

    private var tired: PCEntry {
        PCEntry(date: .now, pc: WidgetSamples.pc.pc, note: "Studio PC didn't answer.")
    }

    private var failed: DeckEntry {
        var entry = WidgetSamples.deck(8)
        entry.note = "Studio PC didn't answer."
        return entry
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                HStack(spacing: 20) {
                    home(158, 158) { PCWidgetView(entry: WidgetSamples.pc, family: .systemSmall) }
                    home(158, 158) { DeckWidgetView(entry: WidgetSamples.deck(4), family: .systemSmall) }
                }
                home(338, 158) { PCWidgetView(entry: tired, family: .systemMedium) }
                home(338, 158) { DeckWidgetView(entry: WidgetSamples.deck(8), family: .systemMedium) }
                    .named("widget.deck.wide")
                // On the smallest iPhones, and right after a tap that didn't work.
                home(292, 141) { DeckWidgetView(entry: WidgetSamples.deck(8), family: .systemMedium) }
                    .named("widget.deck.narrow")
                home(292, 141) { DeckWidgetView(entry: failed, family: .systemMedium) }
                    .named("widget.deck.note")
                HStack(spacing: 20) {
                    home(158, 158) { PCWidgetView(entry: PCEntry(date: .now), family: .systemSmall) }
                    lock(76, 76) { PCWidgetView(entry: WidgetSamples.pc, family: .accessoryCircular) }
                    lock(76, 76) { DeckWidgetView(entry: WidgetSamples.deck(1), family: .accessoryCircular) }
                }
                ForEach(Self.tasks, id: \.self) { phase in
                    Paper(content: TaskActivityView(title: "cargo test", pcName: "Studio PC", phase: phase), inset: 0)
                        .frame(width: 338)
                        .clipShape(.rect(cornerRadius: 24, style: .continuous))
                }
                // iOS puts nothing behind these two: their words stand on the wallpaper.
                PCWidgetView(entry: WidgetSamples.pc, family: .accessoryRectangular).frame(width: 172, height: 76).foregroundStyle(.white)
                PCWidgetView(entry: WidgetSamples.pc, family: .accessoryInline).frame(width: 257, height: 26).foregroundStyle(.white)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 24)
        }
        .background(.gray)
        .nlTheme(appearance)
        .accessibilityIdentifier("widgets")
    }

    private func home(_ width: CGFloat, _ height: CGFloat, @ViewBuilder _ content: () -> some View) -> some View {
        Paper(content: content())
            .frame(width: width, height: height)
            .clipShape(.rect(cornerRadius: 24, style: .continuous))
    }

    private func lock(_ width: CGFloat, _ height: CGFloat, @ViewBuilder _ content: () -> some View) -> some View {
        content()
            .frame(width: width, height: height)
            .foregroundStyle(.white)
            .background(.black.opacity(0.35), in: .rect(cornerRadius: min(height / 2, 20)))
    }

    private struct Paper<Content: View>: View {
        let content: Content
        var inset: CGFloat = 16
        @Environment(\.nlTheme) private var theme

        var body: some View {
            content.padding(inset).background(theme.colors.page)
        }
    }
}

private extension View {
    /// For a test that looks whether everything is inside.
    func named(_ name: String) -> some View {
        accessibilityElement(children: .contain).accessibilityIdentifier(name)
    }
}
#endif
