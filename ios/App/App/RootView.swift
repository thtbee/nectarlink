// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI

/// The three tabs, what opens on top of each, and the sheets.
struct RootView: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router

    var body: some View {
        @Bindable var router = router
        TabView(selection: $router.tab) {
            Tab(String(localized: "tab.home", defaultValue: "Home"), systemImage: "house", value: Router.Tab.home) {
                stack($router.homePath, .home)
            }
            Tab(String(localized: "tab.remote", defaultValue: "Remote"), systemImage: "rectangle.and.hand.point.up.left", value: Router.Tab.remote) {
                stack($router.remotePath, .remote)
            }
            Tab(String(localized: "tab.settings", defaultValue: "Settings"), systemImage: "gearshape", value: Router.Tab.settings) {
                stack($router.settingsPath, .settings)
            }
        }
        .sheet(item: $router.sheet) { sheet in
            ScreenMap.sheet(sheet)
        }
        .onChange(of: model.pcs.map(\.id)) { old, new in
            for gone in Set(old).subtracting(new) { router.leave(pc: gone) }
        }
    }

    private func stack(_ path: Binding<[Router.Destination]>, _ tab: Router.Tab) -> some View {
        NavigationStack(path: path) {
            ScreenMap.root(tab)
                .navigationDestination(for: Router.Destination.self) { ScreenMap.screen($0) }
        }
    }
}
