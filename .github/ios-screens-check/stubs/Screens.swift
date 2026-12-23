import Foundation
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
