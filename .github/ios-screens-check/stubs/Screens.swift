import Foundation
import NectarlinkDesign

enum NLTileState: Sendable, Equatable { case normal, on, loading, unavailable, locked, failed }
enum ScreenStates { static let isActive = true }
enum TransferWords {
    static func title(names: [String], files: Int) -> String { names.count == 1 ? names[0] : "\(files) files" }
}
