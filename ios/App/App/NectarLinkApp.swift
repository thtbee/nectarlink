// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
            Group {
                // Without them nobody sees this: the iPhone is still locked.
                if let services = delegate.stage.services {
                    root(services)
                        .environment(services.model)
                        .environment(services.router)
                        .environment(services.pairing)
                        .environment(services.doorbell)
                        .nlTheme(services.model.appearance)
                        .id(ObjectIdentifier(services))
                }
            }
            .onOpenURL { delegate.stage.open($0) }
        }
        .onChange(of: scenePhase, initial: true) {
            delegate.stage.scene(isActive: scenePhase == .active, isBackground: scenePhase == .background)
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
        BackupTask.register { [stage] task in
            guard let services = stage.services else { return task.setTaskCompleted(success: false) }
            services.backUp(task)
        }
        return true
    }
}

/// Holds the one app there is, or in a Debug build a made-up one.
///
/// iOS can start the app after a restart, before the iPhone was unlocked once. Its settings then
/// look empty and its files can't be read, so nothing is built until they can.
@MainActor
@Observable
final class Stage {
    /// Nil until the iPhone was unlocked once since it restarted.
    private(set) var services: AppServices?
    @ObservationIgnored private var unlocking: (any NSObjectProtocol)?
    /// Where the app's window is. Nil when there was none so far.
    @ObservationIgnored private var phase: (isActive: Bool, isBackground: Bool)?
    @ObservationIgnored private let firstUnlock: FirstUnlock
    /// A link that came too early.
    @ObservationIgnored private var link: URL?

    init(firstUnlock: FirstUnlock = .standard) {
        self.firstUnlock = firstUnlock
        #if DEBUG
        if let state = PreviewModel.requested() {
            perform(state)
            return
        }
        #endif
        start()
    }

    /// Builds the app, now or as soon as its files can be read.
    private func start() {
        guard services == nil else { return }
        guard firstUnlock.hasHappened else {
            guard unlocking == nil else { return }
            unlocking = NotificationCenter.default.addObserver(
                forName: UIApplication.protectedDataDidBecomeAvailableNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.start() }
            }
            return
        }
        if let unlocking { NotificationCenter.default.removeObserver(unlocking) }
        unlocking = nil
        let services = AppServices()
        self.services = services
        begin(services)
        if let phase { services.scene(isActive: phase.isActive, isBackground: phase.isBackground) }
        if let link { open(link) }
        link = nil
    }

    /// What has to run as the app starts, whether there's a screen or not.
    private func begin(_ services: AppServices) {
        services.model.notifier.activate()
        // Now, not with the first screen: there may never be one, when a PC's doorbell started this.
        services.doorbell.activate()
    }

    #if DEBUG
    private func perform(_ state: PreviewModel.State) {
        services?.lifecycle.disappeared()
        let made = AppServices(preview: state)
        services = made
        begin(made)
        ScreenStates.prepare(made.model, made.router)
    }
    #endif

    func scene(isActive: Bool, isBackground: Bool) {
        phase = (isActive, isBackground)
        // On screen, it's unlocked: should iOS's word have been missed.
        if services == nil, isActive {
            start()
            return
        }
        services?.scene(isActive: isActive, isBackground: isBackground)
    }

    func open(_ url: URL) {
        #if DEBUG
        // `nectarlink://ui-test?state=connected`: for iPhones where nobody can type a command line.
        if url.host() == "ui-test" {
            let name = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "state" }?.value
            guard let state = name.flatMap(PreviewModel.State.init) else { return }
            perform(state)
            return
        }
        #endif
        guard let services else {
            link = url
            return
        }
        services.opened(url)
    }
}
