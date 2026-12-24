public final class AVAudioApplication: Sendable {
    public enum Permission: Sendable { case denied, granted }
    public static let shared = AVAudioApplication()
    public let recordPermission = Permission.granted
    public static func requestRecordPermission() async -> Bool { true }
}
