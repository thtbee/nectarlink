import AVFoundation
import Foundation
import NectarlinkCore

extension ProcessInfo {
    enum ThermalState { case nominal, fair, serious, critical }
    var thermalState: ThermalState { .nominal }
}
@MainActor final class CameraAccess {
    enum State { case allowed, refused }
    let state = State.allowed
    func ask() async {}
}
@MainActor final class SystemWebcamCamera: WebcamCamera {
    var session: AVCaptureSession? { nil }
    func start(_ choice: WebcamChoice, into pipeline: WebcamPipeline, told: @escaping @MainActor (WebcamNews) -> Void) async throws -> WebcamAbility { fatalError() }
    func change(_ choice: WebcamChoice) async throws -> WebcamAbility { fatalError() }
    func zoom(to zoom: Double) {}
    func torch(_ on: Bool) {}
    func stop() async {}
}
@MainActor enum WebcamPreview { static func center() -> WebcamCenter? { nil } }
enum WebcamPacket { enum Codec: String, Sendable { case h264, h265 } }
/// Without an encoder: it says that the first picture went as soon as it's there.
final class WebcamPipeline: Sendable {
    enum End: Equatable, Sendable { case closed, failed }
    struct Setting: Equatable, Sendable { var choice: WebcamChoice; var largest: WebcamChoice.Size }
    init(stream: MirrorStream, codec: WebcamPacket.Codec, setting: Setting, began: @escaping @Sendable () -> Void, over: @escaping @Sendable (End) -> Void) {}
    func change(_ new: Setting) {}
    func requestWhole() {}
    func stop() {}
}
