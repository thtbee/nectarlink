// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI
import UIKit

/// Which way the screen may be held. Upright everywhere, except on the few screens that also turn.
/// The app delegate asks here for `supportedInterfaceOrientationsFor`.
@MainActor
enum ScreenTurning {
    private(set) static var allowed: UIInterfaceOrientationMask = .portrait

    fileprivate static func allow(_ orientations: UIInterfaceOrientationMask) {
        guard orientations != allowed else { return }
        allowed = orientations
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
