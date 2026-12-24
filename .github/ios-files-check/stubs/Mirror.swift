import Foundation
import NectarlinkCore
/// Takes the picture's place: the flow around it is what's tested here.
final class MirrorPipeline: @unchecked Sendable {
    init(video: MirrorStream, sound: MirrorStream?, maxSize: Int, fps: Int, bitrate: Int, over: @escaping @Sendable (MirrorEndReason) -> Void) {}
    func requestWhole() {}
    func stop() {}
}
@MainActor enum MirrorPreview {
    static func center() -> MirrorCenter? { nil }
    nonisolated static func stream() -> MirrorStream { MirrorStream(noHandle: .init()) }
}
