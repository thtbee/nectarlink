import Foundation
import NectarlinkCore
import NectarlinkDesign

enum NLTileState: Sendable, Equatable { case normal, on, loading, unavailable, locked, failed }
enum ScreenStates { static let isActive = true }
enum TransferWords {
    static func title(names: [String], files: Int) -> String { names.count == 1 ? names[0] : "\(files) files" }
}

extension URL {
    static var applicationSupportDirectory: URL { FileManager.default.temporaryDirectory.appending(path: "support") }
    static var documentsDirectory: URL { FileManager.default.temporaryDirectory.appending(path: "documents") }
}

/// Only pairing uses it, and shell's own check tests that.
struct LinkInbox: Sendable {
    init(defaults: UserDefaults) {}
    func finish(_ link: PairingLink) {}
}

/// Takes the PC's pictures without a decoder.
final class ScreenVideo: Sendable {
    enum News: Equatable, Sendable {
        case format(width: Int, height: Int, display: UInt32?)
        case shows, needsWholePicture, ended, failed, uncovered
        case covered(isLocked: Bool)
    }
    init(pc: String, tell: @escaping @MainActor @Sendable (News) -> Void) {}
    func begin(_ display: UInt32?) {}
}
enum PreviewPicture {
    static let displays: [PcDisplay] = []
    static let windows: [PcWindow] = []
    static func events(pc: String, display: UInt32?, isWindow: Bool) -> [Event] { [] }
}
struct CGVector: Equatable, Sendable {
    var dx: Double
    var dy: Double
    static let zero = CGVector(dx: 0, dy: 0)
}
@MainActor final class DeskReminders: DeskReminding {
    func schedule(_ tasks: [DeskTask]) {}
}
enum FilesPreview {
    static func transfer(of files: [FileToSend], for pc: String) -> Transfer { fatalError("not here") }
}
struct MirrorRequest: Sendable { init(pc: String) {} }
@MainActor final class MirrorCenter {
    static let shared = MirrorCenter()
    func requested(_ request: MirrorRequest) {}
}
enum MirrorPreview {
    static func stream() -> MirrorStream { fatalError("not here") }
}

