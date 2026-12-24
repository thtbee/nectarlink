// SPDX-License-Identifier: GPL-3.0-or-later
import NectarlinkDesign
import Observation
import SwiftUI
import UIKit

@main
struct NectarLinkApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            let services = delegate.stage.services
            root(services)
                .environment(services.model)
                .environment(services.router)
                .environment(services.pairing)
                .environment(services.doorbell)
                .nlTheme(services.model.appearance)
                .onOpenURL { delegate.stage.open($0) }
                .id(ObjectIdentifier(services))
        }
        .onChange(of: scenePhase, initial: true) {
            delegate.stage.services.scene(isActive: scenePhase == .active, isBackground: scenePhase == .background)
        }
    }

    @ViewBuilder private func root(_ services: AppServices) -> some View {
        #if DEBUG
        if WidgetGallery.isAsked { WidgetGallery(appearance: services.model.appearance) } else { RootView() }
        #else
        RootView()
        #endif
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    /// Made before the first screen, and also when iOS starts the app without one, for a
    /// Shortcut.
    let stage = Stage()

    /// Upright, except while a screen that turns is showing.
    static var allowedOrientations: UIInterfaceOrientationMask = .portrait

    func application(_ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        Self.allowedOrientations
    }

    func application(
        _ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        stage.services.model.notifier.activate()
        BackupTask.register { [stage] in stage.services.backUp($0) }
        // Now, not with the first screen: there may never be one, when a PC's doorbell started this.
        stage.services.doorbell.activate()
        return true
    }
}

/// Holds the one app there is, or in a Debug build a made-up one.
@MainActor
@Observable
final class Stage {
    private(set) var services: AppServices

    init() {
        #if DEBUG
        if let state = PreviewModel.requested() {
            services = AppServices(preview: state)
            ScreenStates.prepare(services.model, services.router)
            return
        }
        #endif
        services = AppServices()
    }

    func open(_ url: URL) {
        #if DEBUG
        // `nectarlink://ui-test?state=connected`: for iPhones where nobody can type a command line.
        if url.host() == "ui-test" {
            let name = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "state" }?.value
            guard let state = name.flatMap(PreviewModel.State.init) else { return }
            services.lifecycle.disappeared()
            services = AppServices(preview: state)
            ScreenStates.prepare(services.model, services.router)
            return
        }
        #endif
        services.opened(url)
    }
}
