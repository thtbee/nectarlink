// SPDX-License-Identifier: GPL-3.0-or-later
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

    private var tired: PCEntry {
        PCEntry(date: .now, pc: WidgetSamples.pc.pc, note: "Studio PC didn't answer.")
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
                HStack(spacing: 20) {
                    home(158, 158) { PCWidgetView(entry: PCEntry(date: .now), family: .systemSmall) }
                    lock(76, 76) { PCWidgetView(entry: WidgetSamples.pc, family: .accessoryCircular) }
                    lock(76, 76) { DeckWidgetView(entry: WidgetSamples.deck(1), family: .accessoryCircular) }
                }
                lock(172, 76) { PCWidgetView(entry: WidgetSamples.pc, family: .accessoryRectangular) }
                lock(257, 26) { PCWidgetView(entry: WidgetSamples.pc, family: .accessoryInline) }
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
        @Environment(\.nlTheme) private var theme

        var body: some View {
            content.padding(16).background(theme.colors.page)
        }
    }
}
#endif
