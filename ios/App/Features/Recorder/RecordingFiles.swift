// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AudioToolbox
import AVFoundation
import Foundation

extension RecordingStore {
    static let shared = RecordingStore(
        folder: URL.applicationSupportDirectory.appending(path: "NectarLink/Recordings", directoryHint: .isDirectory),
        wrap: { try await RecordingFiles.wrap($0, into: $1) }, measure: { await RecordingFiles.seconds(of: $0) }
    )

    nonisolated static var protection: [FileAttributeKey: Any]? { [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication] }
}

enum RecordingFiles {
    enum Failure: Error { case cantWrap(OSStatus) }

    /// The core asks for a file by this when its turn comes. A path wouldn't do: iOS gives the
    /// app a new folder with every update.
    static let scheme = "nectarlink-rec"

    static func address(_ name: String) -> String {
        scheme + ":" + (name.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "")
    }

    static func name(_ address: String) -> String? {
        guard address.hasPrefix(scheme + ":"), let name = String(address.dropFirst(scheme.count + 1)).removingPercentEncoding,
              !name.isEmpty, !name.contains("/"), !name.hasPrefix(".") else { return nil }
        return name
    }

    /// An open file for the core, which closes it. Nil when it isn't one of ours, or gone.
    static func open(_ address: String, in folder: URL) -> Int32? {
        guard let name = name(address) else { return nil }
        let descriptor = Darwin.open(folder.appending(path: name, directoryHint: .notDirectory).path, O_RDONLY | O_CLOEXEC)
        return descriptor >= 0 ? descriptor : nil
    }

    static func seconds(of file: URL) async -> Double? {
        guard let time = try? await AVURLAsset(url: file).load(.duration), time.isNumeric else { return nil }
        return time.seconds
    }

    /// The same sound in a file every player knows, with nothing encoded a second time: each
    /// piece of it is copied as it is. (AVFoundation's reader and writer can't: from this kind of
    /// file the reader gives pieces without their sizes, and the writer wants those.)
    ///
    /// Nil only when there's nothing in it. Anything else that goes wrong is an error, so the
    /// part is kept and tried again.
    static func wrap(_ part: URL, into whole: URL) async throws -> Double? {
        let size = try part.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        guard size > 0 else { return nil }
        do {
            guard try copyPieces(from: part, to: whole) > 0 else { throw Failure.cantWrap(0) }
        } catch {
            // Half a file only takes room, perhaps the room that was missing.
            try? FileManager.default.removeItem(at: whole)
            // A quarter of a second at most: stopped as soon as it began, with no whole piece in it.
            if size < 4096 { return nil }
            throw error
        }
        guard let seconds = await seconds(of: whole), seconds > 0 else { throw Failure.cantWrap(0) }
        return seconds
    }

    /// How many pieces it copied.
    private static func copyPieces(from part: URL, to whole: URL) throws -> Int64 {
        var opened: AudioFileID?
        try check(AudioFileOpenURL(part as CFURL, .readPermission, kAudioFileAAC_ADTSType, &opened))
        guard let source = opened else { throw Failure.cantWrap(0) }
        defer { AudioFileClose(source) }
        var format = AudioStreamBasicDescription()
        var size = UInt32(MemoryLayout<AudioStreamBasicDescription>.size)
        try check(AudioFileGetProperty(source, kAudioFilePropertyDataFormat, &size, &format))

        var made: AudioFileID?
        try check(AudioFileCreateWithURL(whole as CFURL, kAudioFileM4AType, &format, .eraseFile, &made))
        guard let target = made else { throw Failure.cantWrap(0) }
        var isClosed = false
        defer { if !isClosed { AudioFileClose(target) } }
        // What a player has to know before the first piece. This kind of file has it in the head
        // of each one, and iOS doesn't always give it as one.
        let about = cookie(of: source) ?? Self.about(rate: Int(format.mSampleRate), channels: Int(format.mChannelsPerFrame))
        try about.withUnsafeBytes { bytes in
            guard let base = bytes.baseAddress else { return }
            try check(AudioFileSetProperty(target, kAudioFilePropertyMagicCookieData, UInt32(bytes.count), base))
        }

        let most = 256, room = most * 2048
        var buffer = [UInt8](repeating: 0, count: room)
        var pieces = [AudioStreamPacketDescription](repeating: .init(), count: most)
        var at: Int64 = 0
        while true {
            var count = UInt32(most), bytes = UInt32(room)
            let status = AudioFileReadPacketData(source, false, &bytes, &pieces, at, &count, &buffer)
            // A part that was cut off ends in the middle of a piece. What came before it counts.
            guard count > 0, bytes > 0 else {
                if at == 0, status != noErr, status != kAudioFileEndOfFileError { throw Failure.cantWrap(status) }
                break
            }
            var written = count
            try check(AudioFileWritePackets(target, false, bytes, pieces, at, &written, buffer))
            guard written == count else { throw Failure.cantWrap(0) }
            at += Int64(count)
        }
        // Only now everything is on disk: a full iPhone shows here at the latest.
        isClosed = true
        try check(AudioFileClose(target))
        return at
    }

    private static func check(_ status: OSStatus) throws {
        guard status == noErr else { throw Failure.cantWrap(status) }
    }

    private static func cookie(of file: AudioFileID) -> [UInt8]? {
        var size: UInt32 = 0
        guard AudioFileGetPropertyInfo(file, kAudioFilePropertyMagicCookieData, &size, nil) == noErr, size > 0 else { return nil }
        var cookie = [UInt8](repeating: 0, count: Int(size))
        guard AudioFileGetProperty(file, kAudioFilePropertyMagicCookieData, &size, &cookie) == noErr else { return nil }
        return Array(cookie.prefix(Int(size)))
    }

    /// The same in the words of the standard (ISO 14496-1 and -3): AAC, so many samples a second,
    /// so many channels.
    static func about(rate: Int, channels: Int) -> [UInt8] {
        let rates = [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000]
        let index = rates.firstIndex(of: rate) ?? 3
        let sound = 2 << 11 | index << 7 | min(max(channels, 1), 7) << 3
        func part(_ tag: UInt8, _ content: [UInt8]) -> [UInt8] { [tag, 0x80, 0x80, 0x80, UInt8(content.count)] + content }
        let details = part(5, [UInt8(sound >> 8), UInt8(sound & 0xff)])
        // Kind of stream, then the room it needs and its bits a second: nobody reads those.
        let decoder = part(4, [0x40, 0x15, 0, 0x18, 0, 0, 1, 0xf4, 0, 0, 1, 0xf4, 0] + details)
        return part(3, [0, 0, 0] + decoder + part(6, [2]))
    }
}
