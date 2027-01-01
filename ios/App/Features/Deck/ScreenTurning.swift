// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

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

    /// Turns a page that opened with the iPhone on its side already.
    ///
    /// iOS turns a page when the iPhone moves. One that may turn only once it shows has missed that,
    /// and being told that it may is not enough: iOS has to hear which way. It may not listen in the
    /// app's first moments, so this tries for two seconds. With the rotation locked, iOS doesn't say
    /// that the iPhone lies on its side, and the page stays upright.
    static func settle() async {
        let device = UIDevice.current
        device.beginGeneratingDeviceOrientationNotifications()
        defer { device.endGeneratingDeviceOrientationNotifications() }
        for _ in 0..<8 {
            let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
            note("iPhone \(device.orientation.rawValue), \(state(of: scene))")
            // A turned iPhone's left is the page's right.
            let side: UIInterfaceOrientationMask? = switch device.orientation {
            case .landscapeLeft: .landscapeRight
            case .landscapeRight: .landscapeLeft
            default: nil
            }
            if let scene, isSideways(scene) { return }
            if let side, let scene, scene.activationState == .foregroundActive {
                scene.requestGeometryUpdate(.iOS(interfaceOrientations: side)) { @Sendable error in
                    let words = "\(error)"
                    Task { @MainActor in note("iOS said no: \(words)") }
                }
            }
            guard (try? await Task.sleep(for: .milliseconds(250))) != nil else { return }
        }
        note("gave up, \(state(of: UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first))")
    }

    /// Whether the page really lies on its side. The scene's own word for it was wrong once: "on its
    /// side" over a page that stood upright.
    private static func isSideways(_ scene: UIWindowScene) -> Bool {
        guard let size = window(of: scene)?.bounds.size else { return false }
        return size.width > size.height
    }

    private static func window(of scene: UIWindowScene) -> UIWindow? { scene.keyWindow ?? scene.windows.first }

    /// How the page is held, in numbers, for a test that fails.
    private static func state(of scene: UIWindowScene?) -> String {
        guard let scene else { return "no scene" }
        let shown = window(of: scene)
        let may = shown?.rootViewController?.supportedInterfaceOrientations.rawValue
        let size = shown.map { "\(Int($0.bounds.width))x\(Int($0.bounds.height))" } ?? "none"
        return "window \(size), page \(scene.effectiveGeometry.interfaceOrientation.rawValue), scene \(scene.activationState.rawValue), may \(may.map(String.init) ?? "?")"
    }

    /// Only a UI test reads it.
    private static func note(_ words: @autoclosure () -> String) {
        #if DEBUG
        if TurnNotes.isAsked { TurnNotes.shared.lines.append(words()) }
        #endif
    }

    /// The pages on screen that turn. While one replaces another both can be there, in either order.
    private static var pages: Set<UUID> = []

    static func appeared(_ page: UUID) {
        pages.insert(page)
        note("page came")
        allow([.portrait, .landscape])
    }

    static func disappeared(_ page: UUID) {
        pages.remove(page)
        note("page went")
        if pages.isEmpty { allow(.portrait) }
    }

    static func allow(_ orientations: UIInterfaceOrientationMask) {
        guard orientations != AppDelegate.allowedOrientations else { return }
        AppDelegate.allowedOrientations = orientations
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows { window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations() }
        }
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            // Held sideways when the screen goes: back upright.
            if orientations == .portrait, isSideways(scene) || scene.effectiveGeometry.interfaceOrientation.isLandscape {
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
    @State private var page = UUID()
    @State private var isShown = false
    @State private var isSettled = false

    func body(content: Content) -> some View {
        // One view around whatever the page shows. A page that shows something else on its side swaps
        // its contents while it turns, and the old ones going away must not count as the page going:
        // that turned it back.
        ZStack { content }
            .onAppear {
                isShown = true
                ScreenTurning.appeared(page)
            }
            .onDisappear {
                isShown = false
                isSettled = false
                ScreenTurning.disappeared(page)
            }
            // Once each time it opens: whoever turned the picture by hand later keeps it that way.
            .task(id: isShown && phase == .active) {
                guard isShown, phase == .active, !isSettled else { return }
                await ScreenTurning.settle()
                if !Task.isCancelled { isSettled = true }
            }
        #if DEBUG
            .overlay(alignment: .bottom) { if TurnNotes.isAsked { TurnNotesText() } }
        #endif
    }
}

#if DEBUG
/// What iOS answered when a page asked to be turned, for the failure text of a UI test that starts
/// the app with `-nl-turn-notes`.
@MainActor
@Observable
final class TurnNotes {
    static let shared = TurnNotes()
    static let isAsked = ProcessInfo.processInfo.arguments.contains("-nl-turn-notes")
    var lines: [String] = []
}

private struct TurnNotesText: View {
    var body: some View {
        Color.clear.frame(width: 2, height: 2)
            .accessibilityElement()
            .accessibilityLabel(TurnNotes.shared.lines.joined(separator: "; "))
            .accessibilityIdentifier("turn.notes")
            .allowsHitTesting(false)
    }
}
#endif
