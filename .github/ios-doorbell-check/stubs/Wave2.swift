import Foundation
import NectarlinkCore
import NectarlinkShared
import Observation

/// What other parts of the app bring along and the doorbell has nothing to do with.
@MainActor @Observable final class BackupCenter {
    init(defaults: UserDefaults) {}
}
@MainActor final class ShareKeyKeeper {}
struct CaptureRequest: Hashable, Sendable {
    var pc: String
    var id: String
    var isScan: Bool
}
extension AppGroup { static let appearanceKey = "appearance" }
enum PCFilesPreview {
    static func list(_ path: String) throws -> [RemoteStorageEntry] { [] }
    static func save(_ path: String, in folder: String) throws -> Transfer { throw NectarlinkError.NotFound }
}
enum CaptureWords {
    static func question(_ request: CaptureRequest, pc: String) -> String { pc }
}
