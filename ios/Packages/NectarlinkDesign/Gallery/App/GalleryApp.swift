// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI

/// Every component of the design package, a page each. The test starts it with
/// `-page buttons -look graphite -mode dark -seed honey`; without a page it's a list to browse.
@main
struct GalleryApp: App {
    private let defaults = UserDefaults.standard

    var body: some Scene {
        WindowGroup {
            GalleryRoot(
                page: defaults.string(forKey: "page").flatMap(GalleryPage.init),
                appearance: NLAppearance(
                    look: defaults.string(forKey: "look").flatMap(NLLook.init) ?? .bloom,
                    mode: defaults.string(forKey: "mode").flatMap(NLMode.init) ?? .system,
                    seed: defaults.string(forKey: "seed").flatMap(NLSeed.init) ?? .standard
                )
            )
            // A picture is taken when the app has come to rest.
            .environment(\.nlHoldsStill, defaults.string(forKey: "page") != nil)
        }
    }
}

enum GalleryPage: String, CaseIterable, Identifiable {
    case home, buttons, tiles, rows, states, messages, forms, type, colors, sheet, tallSheet, empty

    var id: String { rawValue }
}

struct GalleryRoot: View {
    let page: GalleryPage?
    @State var appearance: NLAppearance

    var body: some View {
        Group {
            if let page {
                if page == .home {
                    HomePage()
                } else {
                    NavigationStack { PageView(page: page, appearance: $appearance) }
                }
            } else {
                NavigationStack {
                    NLScreen("Gallery", large: true) {
                        NLAppearancePicker($appearance)
                        NLSection("Pages") {
                            ForEach(GalleryPage.allCases) { page in
                                NavigationLink {
                                    PageView(page: page, appearance: $appearance)
                                } label: {
                                    NLRow(page.rawValue.capitalized, accessory: .forward)
                                }
                                .buttonStyle(NLRowStyle())
                            }
                        }
                    }
                }
            }
        }
        .nlTheme(appearance)
    }
}

private struct PageView: View {
    let page: GalleryPage
    @Binding var appearance: NLAppearance

    var body: some View {
        switch page {
        case .home: HomePage()
        case .buttons: ButtonsPage()
        case .tiles: TilesPage()
        case .rows: RowsPage()
        case .states: StatesPage()
        case .messages: MessagesPage()
        case .forms: FormsPage(appearance: $appearance)
        case .type: TypePage()
        case .colors: ColorsPage()
        case .sheet: SheetPage(tall: false)
        case .tallSheet: SheetPage(tall: true)
        case .empty: EmptyPage()
        }
    }
}
