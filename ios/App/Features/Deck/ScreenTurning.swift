// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI
import UIKit

/// Which way the screen may be held. Upright everywhere, except on the few screens that also turn.
@MainActor
enum ScreenTurning {
    /// Turns the screen on its side, for the gamepad.
    static func lieDown() {
        allow(.landscape)
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscape))
        }
    }

    /// Turns the picture the other way, on a screen that may turn, also with the iPhone's rotation locked.
    static func turn(sideways: Bool) {
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: sideways ? .landscape : .portrait))
        }
    }

    /// Has iOS look again which way the screen may be held, and turn it to how it is.
    static func askAgain() {
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows { window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations() }
        }
    }

    static func allow(_ orientations: UIInterfaceOrientationMask) {
        guard orientations != AppDelegate.allowedOrientations else { return }
        AppDelegate.allowedOrientations = orientations
        askAgain()
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            // Held sideways when the screen goes: back upright.
            if orientations == .portrait, scene.effectiveGeometry.interfaceOrientation.isLandscape {
                scene.requestGeometryUpdate(.iOS(interfaceOrientations: .portrait))
            }
        }
    }
}

extension View {
    /// This screen turns with the iPhone while it shows.
    func turnsWithPhone() -> some View { modifier(TurnsWithPhone()) }
}

private struct TurnsWithPhone: ViewModifier {
    @Environment(\.scenePhase) private var phase
    @State private var isShown = false

    /// Off only in the UI test that shows what happens without it.
    private static var asksAgain: Bool {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-nl-turn-asks-once") { return false }
        #endif
        return true
    }

    func body(content: Content) -> some View {
        content
            .onAppear {
                isShown = true
                ScreenTurning.allow([.portrait, .landscape])
            }
            .onDisappear {
                isShown = false
                ScreenTurning.allow(.portrait)
            }
            // The app was opened right onto this screen, with the iPhone on its side already: iOS
            // heard that it may turn before it listened, so it hears it again.
            .onChange(of: phase) {
                if phase == .active, isShown, Self.asksAgain { ScreenTurning.askAgain() }
            }
    }
}
