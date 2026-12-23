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

    static func allow(_ orientations: UIInterfaceOrientationMask) {
        guard orientations != AppDelegate.allowedOrientations else { return }
        AppDelegate.allowedOrientations = orientations
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows { window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations() }
            // Held sideways when the screen goes: back upright.
            if orientations == .portrait, scene.effectiveGeometry.interfaceOrientation.isLandscape {
                scene.requestGeometryUpdate(.iOS(interfaceOrientations: .portrait))
            }
        }
    }
}

extension View {
    /// This screen turns with the iPhone while it shows.
    func turnsWithPhone() -> some View {
        onAppear { ScreenTurning.allow([.portrait, .landscape]) }
            .onDisappear { ScreenTurning.allow(.portrait) }
    }
}
