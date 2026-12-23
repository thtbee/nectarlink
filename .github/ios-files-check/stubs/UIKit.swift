import Foundation
@_exported import UniformTypeIdentifiers
@MainActor public final class UIApplication {
    public enum State { case active, inactive, background }
    public static let shared = UIApplication()
    public var applicationState: State { .active }
}
@MainActor public final class UIImage { public func pngData() -> Data? { nil } }
public final class UIPasteboard: @unchecked Sendable {
    public static let general = UIPasteboard()
    public var hasStrings: Bool { false }
    public var hasURLs: Bool { false }
    public var hasImages: Bool { false }
    public var string: String? { nil }
    public var url: URL? { nil }
    @MainActor public var image: UIImage? { nil }
    public func data(forPasteboardType type: String) -> Data? { nil }
}
/// Not Sendable, as in Apple's headers.
public final class NSItemProvider {
    public init() {}
    public var registeredContentTypes: [UTType] { [] }
    public var suggestedName: String? { nil }
}
