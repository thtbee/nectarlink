// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI

/// The welcome at first, then the three tabs, what opens on top of each, the sheets, and
/// what a PC may put over any of them.
struct RootView: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.nlTheme) private var theme

    var body: some View {
        // Above the page and not over it: a banner must never cover the way back.
        VStack(spacing: 0) {
            if let arrival = model.arrivals.first {
                ArrivalBanner(arrival: arrival)
            } else if model.access.photosInUse {
                PhotosInUseBanner()
            }
            if model.welcomeSeen { Tabs() } else { WelcomeScreen(finish: finish) }
        }
        .background { theme.colors.page.ignoresSafeArea() }
        .nlAnimation(.standard, value: model.arrivals.first)
        .nlAnimation(.standard, value: model.access.photosInUse)
        .onChange(of: model.access.photosInUse) { _, inUse in UIApplication.shared.isIdleTimerDisabled = inUse || WebcamCenter.shared.pc != nil }
        .modifier(RootSheets())
        // iOS would lock the iPhone and close the camera.
        .keepsScreenOn(WebcamCenter.shared.pc != nil)
        .overlay {
            if let pc = model.ringing { RingingScreen(pc: pc) }
        }
        .onChange(of: model.pcs.map(\.id)) { old, new in
            for gone in Set(old).subtracting(new) { router.leave(pc: gone) }
        }
    }

    private func finish(_ pair: Bool) {
        model.welcomeSeen = true
        if pair { router.sheet = .pair }
    }
}

private struct Tabs: View {
    @Environment(Router.self) private var router

    var body: some View {
        @Bindable var router = router
        TabView(selection: $router.tab) {
            Tab(String(localized: "tab.home", defaultValue: "Home"), systemImage: NLIcon.home.systemName, value: Router.Tab.home) {
                stack($router.homePath, .home)
            }
            Tab(String(localized: "tab.remote", defaultValue: "Remote"), systemImage: NLIcon.remote.systemName, value: Router.Tab.remote) {
                stack($router.remotePath, .remote)
            }
            Tab(String(localized: "tab.settings", defaultValue: "Settings"), systemImage: NLIcon.settings.systemName, value: Router.Tab.settings) {
                stack($router.settingsPath, .settings)
            }
        }
    }

    private func stack(_ path: Binding<[Router.Destination]>, _ tab: Router.Tab) -> some View {
        NavigationStack(path: path) {
            ScreenMap.root(tab)
                .navigationDestination(for: Router.Destination.self) { ScreenMap.screen($0) }
        }
    }
}

/// The sheets, one at a time, and the message at the bottom when something didn't work.
private struct RootSheets: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @State private var message: NLMessage?

    func body(content: Content) -> some View {
        @Bindable var router = router
        @Bindable var desk = model.unlockDesk
        content
            .sheet(item: $router.sheet) { ScreenMap.sheet($0) }
            .fullScreenCover(item: $router.viewer) { PCScreenView(request: $0) }
            .fullScreenCover(isPresented: $router.showsDesk) { DeskScreen() }
            .fullScreenCover(item: $router.watch) { WatchScreen(offer: $0) }
            .background {
                Color.clear
                    .sheet(item: question) { UnlockQuestionSheet(question: $0) }
            }
            .background {
                Color.clear
                    .sheet(item: $desk.comparison) { UnlockComparisonSheet(comparison: $0) }
            }
            .onChange(of: model.unlockDesk.question) { _, question in
                // A PC waits half a minute for the answer: whatever sheet is open makes room.
                guard question != nil else { return }
                router.sheet = nil
                router.viewer = nil
                router.showsDesk = false
                router.watch = nil
            }
            .nlToast($message)
            .onChange(of: model.lastError?.id, initial: true) {
                if let problem = model.lastError { message = NLMessage(problem.text, isError: true) }
            }
            .onChange(of: message) { _, shown in
                if shown == nil { model.lastError = nil }
            }
    }

    /// Swiped away, it's a no.
    private var question: Binding<UnlockQuestion?> {
        Binding {
            router.sheet == nil ? model.unlockDesk.question : nil
        } set: { new in
            if new == nil, let open = model.unlockDesk.question { model.unlockDesk.answer(open.id, .no) }
        }
    }
}
