import Foundation
import NectarlinkCore
import NectarlinkDesign
import NectarlinkShared
import UIKit
extension String { init(localized key: StaticString, defaultValue: String, table: Int) { self = defaultValue } }
@MainActor enum PhotoExport {
    static func export(_ provider: NSItemProvider, liveVideo: Bool, to folder: URL, number: @escaping @Sendable () -> Int, fraction: @escaping @Sendable (Double) -> Void) async throws -> [OutgoingSources.Item] { [] }
}
final class SystemContinuedRun: ContinuedRun {
    func start(title: String, subtitle: String, ended: @escaping @MainActor (ContinuedRunEnd) -> Void) -> Bool { false }
    func show(title: String, subtitle: String, completed: Int64, of total: Int64) {}
    func finish(success: Bool) {}
}
@MainActor enum FilesPreview {
    static func center() -> TransferCenter? { nil }
    nonisolated static func transfer(of files: [FileToSend], for pc: String) -> Transfer { PreviewModel.transfer("x", .outgoing, [], total: 1, done: 1, .running) }
}
