import Foundation

enum RecordingFiles {
    static func address(_ name: String) -> String { "nectarlink-rec:" + name }
}
extension RecordingStore {
    nonisolated static var protection: [FileAttributeKey: Any]? { nil }
}
