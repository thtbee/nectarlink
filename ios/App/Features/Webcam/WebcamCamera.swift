// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation

/// What a camera can do, once it runs.
struct WebcamAbility: Equatable, Sendable {
    /// What it really gives: a front camera may not have the size that was asked for.
    var choice: WebcamChoice
    var largest = WebcamChoice.Size.p1080
    var zoom = WebcamZoom()
    var hasTorch = false
    /// There's one on the other side too.
    var canTurn = true
}

/// What a running camera says by itself.
enum WebcamNews: Equatable, Sendable {
    enum Pause: Equatable, Sendable {
        /// Another app has the camera, a video call for example.
        case taken
        /// iOS closed it because the iPhone is too warm.
        case tooWarm
        /// The app isn't on screen.
        case away
        case other
    }

    case paused(Pause)
    case resumed
    case torch(Bool)
    case heat(WebcamHeat)
    case failed
}

/// Where the pictures come from: this iPhone's cameras, or a made-up one in tests.
@MainActor
protocol WebcamCamera: AnyObject {
    /// Shown as it is, by its own layer: nothing is copied for it.
    var session: AVCaptureSession? { get }
    func start(_ choice: WebcamChoice, into pipeline: WebcamPipeline, told: @escaping @MainActor (WebcamNews) -> Void) async throws -> WebcamAbility
    func change(_ choice: WebcamChoice) async throws -> WebcamAbility
    func zoom(to zoom: Double)
    func torch(_ on: Bool)
    func stop() async
}
