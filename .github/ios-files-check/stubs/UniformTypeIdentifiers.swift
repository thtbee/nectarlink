import Foundation
public struct UTType: Hashable, Sendable {
    public let identifier: String
    let parents: [String]
    public let preferredFilenameExtension: String?
    init(_ id: String, _ parents: [UTType] = [], _ ending: String? = nil) {
        identifier = id
        self.parents = parents.flatMap { [$0.identifier] + $0.parents }
        preferredFilenameExtension = ending
    }
    public init(importedAs id: String, conformingTo parent: UTType? = nil) { self.init(id, parent.map { [$0] } ?? []) }
    public func conforms(to other: UTType) -> Bool { identifier == other.identifier || parents.contains(other.identifier) }
    public static func == (a: UTType, b: UTType) -> Bool { a.identifier == b.identifier }
    public func hash(into h: inout Hasher) { h.combine(identifier) }
    public static let item = UTType("public.item"), data = UTType("public.data", [item]), content = UTType("public.content")
    public static let directory = UTType("public.directory", [item]), folder = UTType("public.folder", [directory]), package = UTType("com.apple.package", [directory])
    public static let url = UTType("public.url", [data]), fileURL = UTType("public.file-url", [url])
    public static let text = UTType("public.text", [data, content]), plainText = UTType("public.plain-text", [text], "txt")
    public static let utf8PlainText = UTType("public.utf8-plain-text", [plainText], "txt")
    public static let image = UTType("public.image", [data, content]), movie = UTType("public.movie", [data, content])
    public static let heic = UTType("public.heic", [image], "heic"), jpeg = UTType("public.jpeg", [image], "jpeg"), png = UTType("public.png", [image], "png")
    public static let quickTimeMovie = UTType("com.apple.quicktime-movie", [movie], "mov"), pdf = UTType("com.adobe.pdf", [data, content], "pdf")
    public static let livePhoto = UTType("com.apple.live-photo")
    public static let audio = UTType("public.audio", [data, content]), mp3 = UTType("public.mp3", [audio], "mp3")
    static let known = [heic, jpeg, png, quickTimeMovie, pdf, plainText, mp3]
    public init?(filenameExtension ending: String) {
        guard let found = Self.known.first(where: { $0.preferredFilenameExtension == ending.lowercased() }) else { return nil }
        self = found
    }
    static func of(_ url: URL, isFolder: Bool) -> UTType {
        if isFolder { return folder }
        return [heic, jpeg, png, quickTimeMovie, pdf, plainText].first { $0.preferredFilenameExtension == url.pathExtension.lowercased() } ?? data
    }
}
// What Linux's Foundation doesn't have. run.sh spells the app's calls this way.
public enum StubKey: Hashable, Sendable {
    case isDirectoryKey, isPackageKey, isRegularFileKey, isSymbolicLinkKey, fileSizeKey, isUbiquitousItemKey, ubiquitousItemDownloadingStatusKey
    case contentModificationDateKey, addedToDirectoryDateKey, creationDateKey, contentTypeKey, isExcludedFromBackupKey
}
public struct StubValues: Sendable {
    public enum Status: Sendable { case notDownloaded, current }
    public init() {}
    public var isDirectory, isRegularFile, isSymbolicLink, isUbiquitousItem, isExcludedFromBackup: Bool?
    public var ubiquitousItemDownloadingStatus: Status?
    public var fileSize: Int?
    public var contentModificationDate, addedToDirectoryDate, creationDate: Date?
    public var contentType: UTType?
}
extension URL {
    public static var applicationSupportDirectory: URL { URL(fileURLWithPath: NSTemporaryDirectory() + "support", isDirectory: true) }
    public static var documentsDirectory: URL { URL(fileURLWithPath: NSTemporaryDirectory() + "documents", isDirectory: true) }
    public func stubValues(forKeys keys: Set<StubKey>) throws -> StubValues {
        let a = try FileManager.default.attributesOfItem(atPath: path)
        let type = a[.type] as? FileAttributeType
        var v = StubValues()
        v.isDirectory = type == .typeDirectory
        v.isRegularFile = type == .typeRegular
        v.isSymbolicLink = type == .typeSymbolicLink
        v.fileSize = (a[.size] as? NSNumber)?.intValue
        v.contentModificationDate = a[.modificationDate] as? Date
        v.creationDate = v.contentModificationDate
        v.contentType = UTType.of(self, isFolder: v.isDirectory == true)
        return v
    }
    public mutating func setStubValues(_ values: StubValues) throws {}
    public func startAccessingSecurityScopedResource() -> Bool { true }
    public func stopAccessingSecurityScopedResource() {}
    public func stubBookmark() throws -> Data {
        guard FileManager.default.fileExists(atPath: path) else { throw CocoaError(.fileNoSuchFile) }
        return Data(path.utf8)
    }
    public init(stubBookmark data: Data, stale: inout Bool) throws {
        let path = String(decoding: data, as: UTF8.self)
        guard FileManager.default.fileExists(atPath: path) else { throw CocoaError(.fileNoSuchFile) }
        self.init(fileURLWithPath: path)
    }
}
/// Not Sendable, as in Apple's headers.
public final class NSFileCoordinator {
    public struct ReadingOptions: OptionSet, Sendable { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static let withoutChanges = ReadingOptions(rawValue: 1) }
    public struct WritingOptions: OptionSet, Sendable { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static let forDeleting = WritingOptions(rawValue: 1), forMoving = WritingOptions(rawValue: 2), forReplacing = WritingOptions(rawValue: 8) }
    public func coordinate(writingItemAt url: URL, options: WritingOptions, error: inout NSError?, byAccessor write: (URL) -> Void) { write(url) }
    public init() {}
    public func cancel() {}
    public func coordinate(readingItemAt url: URL, options: ReadingOptions, error: inout NSError?, byAccessor read: (URL) -> Void) { read(url) }
}
