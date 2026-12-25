// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import UniformTypeIdentifiers

/// Which of the forms another app offers something in is the one to send. An
/// `NSItemProvider` lists them best first.
public enum ItemTypes {
    public enum Kind: Equatable, Sendable {
        /// A file, to be asked for as this type.
        case file(UTType)
        case folder
        case link
        case text
    }

    public static let liveBundle = UTType(importedAs: "com.apple.live-photo-bundle", conformingTo: .package)

    /// What it is, or nothing when it can't be sent.
    public static func kind(of types: [UTType]) -> Kind? {
        if types.contains(where: { $0.conforms(to: .folder) }) { return .folder }
        // A file from the Files app says so, also when it's a text or a web page.
        let isFile = types.contains { $0.conforms(to: .fileURL) }
        if !isFile {
            // Media first: a picture from a web page often brings its address along.
            if let media = media(of: types) { return .file(media) }
            if types.contains(where: { $0.conforms(to: .url) && !$0.conforms(to: .fileURL) }) { return .link }
            if types.contains(where: { $0.conforms(to: .plainText) }) { return .text }
        }
        if let file = original(of: types) { return .file(file) }
        return types.contains { $0.conforms(to: .text) } ? .text : nil
    }

    /// The original of a picked or shared photo, video or document: never the Live Photo,
    /// which isn't a file, but the picture in it.
    public static func original(of types: [UTType]) -> UTType? {
        media(of: types) ?? types.first { isPlain($0) && ($0.conforms(to: .data) || $0.conforms(to: .package)) }
    }

    public static func isLive(_ types: [UTType]) -> Bool {
        types.contains(.livePhoto) || types.contains(liveBundle)
    }

    public static func isVideo(_ types: [UTType]) -> Bool {
        !isLive(types) && types.contains { $0.conforms(to: .movie) }
    }

    /// `IMG_0001.HEIC`: the name it was given, with the ending of the file that really came.
    public static func name(_ suggested: String?, type: UTType, file: URL) -> String {
        guard let suggested, !suggested.isEmpty else { return file.lastPathComponent }
        let ending = file.pathExtension.isEmpty ? (type.preferredFilenameExtension ?? "") : file.pathExtension
        let known = (suggested as NSString).pathExtension
        if ending.isEmpty || known.caseInsensitiveCompare(ending) == .orderedSame { return suggested }
        return "\(suggested).\(ending)"
    }

    private static func media(of types: [UTType]) -> UTType? {
        types.first { isPlain($0) && ($0.conforms(to: .image) || $0.conforms(to: .movie)) }
    }

    /// Not a stand-in for something else.
    private static func isPlain(_ type: UTType) -> Bool {
        type != .livePhoto && type != liveBundle && !type.conforms(to: .url)
    }
}
