// SPDX-License-Identifier: GPL-3.0-or-later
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
    enum Failure: Error { case cantWrap }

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

    /// The same sound in a file every player knows, with nothing encoded a second time.
    static func wrap(_ part: URL, into whole: URL) async throws -> Double? {
        let asset = AVURLAsset(url: part, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
        guard let track = try? await asset.loadTracks(withMediaType: .audio).first else { return nil }
        let length = try await asset.load(.duration)
        guard length.isNumeric, length.seconds > 0.05 else { return nil }
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        let writer = try AVAssetWriter(outputURL: whole, fileType: .m4a)
        let format = try await track.load(.formatDescriptions).first
        let input = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: format)
        guard reader.canAdd(output), writer.canAdd(input) else { throw Failure.cantWrap }
        reader.add(output)
        writer.add(input)
        guard reader.startReading(), writer.startWriting() else { throw reader.error ?? writer.error ?? Failure.cantWrap }
        writer.startSession(atSourceTime: .zero)
        let pump = Pump(output, input)
        await pump.run()
        // A part that was cut off ends in the middle of a piece. What came before it counts.
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? Failure.cantWrap }
        return await seconds(of: whole)
    }

    /// Hands over the pieces as fast as they can be written.
    private final class Pump: @unchecked Sendable {
        private let output: AVAssetReaderTrackOutput
        private let input: AVAssetWriterInput
        private let queue = DispatchQueue(label: "app.nectarlink.recording")
        /// Only on `queue`.
        private var isDone = false

        init(_ output: AVAssetReaderTrackOutput, _ input: AVAssetWriterInput) {
            self.output = output
            self.input = input
        }

        func run() async {
            await withCheckedContinuation { done in
                input.requestMediaDataWhenReady(on: queue) { [self] in
                    while !isDone, input.isReadyForMoreMediaData {
                        if let piece = output.copyNextSampleBuffer(), input.append(piece) { continue }
                        isDone = true
                        input.markAsFinished()
                        done.resume()
                    }
                }
            }
        }
    }
}
