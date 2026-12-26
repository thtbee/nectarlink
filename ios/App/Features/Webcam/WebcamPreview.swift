// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import AVFoundation
import CoreVideo
import Foundation
import NectarlinkCore

/// Made-up states of the webcam for UI tests, asked for with `-nl-webcam <state>` next to
/// `-nl-ui-test connected`. The simulator has no camera. The app you install has none of it.
@MainActor
enum WebcamPreview {
    enum State: String {
        /// Nothing was asked. "Start webcam" then goes through.
        case ready
        case asked, warm, taken, refused
        /// It runs, and the screen goes dark soon.
        case rest
    }

    static func requested(in arguments: [String] = ProcessInfo.processInfo.arguments) -> State? {
        guard let flag = arguments.firstIndex(of: "-nl-webcam"), arguments.indices.contains(flag + 1) else { return nil }
        return State(rawValue: arguments[flag + 1])
    }

    /// One grey picture through the real encoder, and nothing more.
    private final class Camera: WebcamCamera {
        let state: State
        private var told: (@MainActor (WebcamNews) -> Void)?
        let session: AVCaptureSession? = nil

        init(_ state: State) { self.state = state }

        private func ability(_ choice: WebcamChoice) -> WebcamAbility {
            WebcamAbility(
                choice: choice, largest: choice.side == .front ? .p1080 : .p2160, zoom: WebcamZoom(least: 1, most: 60, multiplier: 0.5),
                hasTorch: choice.side == .back
            )
        }

        func start(_ choice: WebcamChoice, into pipeline: WebcamPipeline, told: @escaping @MainActor (WebcamNews) -> Void) async throws -> WebcamAbility {
            self.told = told
            pipeline.queue.async {
                var picture: CVPixelBuffer?
                CVPixelBufferCreate(
                    nil, choice.size.width, choice.size.height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                    [kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any]()] as CFDictionary, &picture
                )
                guard let picture else { return }
                for count in 0..<10 { pipeline.show(picture, at: CMTime(value: Int64(count), timescale: 30)) }
            }
            if state == .taken { Task { try? await Task.sleep(for: .seconds(1)); told(.paused(.taken)) } }
            return ability(choice)
        }

        func change(_ choice: WebcamChoice) async throws -> WebcamAbility { ability(choice) }
        func zoom(to zoom: Double) {}
        func torch(_ on: Bool) { told?(.torch(on)) }
        func stop() async {}
    }

    static func center() -> WebcamCenter? {
        guard ScreenStates.isActive, let state = requested() else { return nil }
        let defaults = UserDefaults(suiteName: "webcam-preview") ?? .standard
        defaults.removePersistentDomain(forName: "webcam-preview")
        return WebcamCenter(
            camera: Camera(state), defaults: defaults, access: { state != .refused }, warmth: { state == .warm ? .warm : .cool }
        )
    }

    static func prepare(_ model: AppModel, _ router: Router) {
        guard let state = requested(), let pc = model.pc else { return }
        let center = WebcamCenter.shared
        center.attach(model, ask: { _ in }, askIsOver: { _ in }, workEnded: {})
        router.jump(to: .home, .webcam(pc.id))
        switch state {
        case .ready: break
        case .asked: center.requested(WebcamRequest(pc: pc.id))
        case .warm, .taken, .refused, .rest: Task { await center.start(on: pc.id) }
        }
    }
}
#endif
