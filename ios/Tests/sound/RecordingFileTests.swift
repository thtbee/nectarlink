// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation
import Testing
@testable import NectarLink

/// What the recorder writes, made into a file every player knows, by Apple's own code.
@MainActor
@Suite("Recording files")
struct RecordingFileTests {
    private let folder = FileManager.default.temporaryDirectory.appending(path: "recording-files-\(UUID().uuidString)")

    /// Two seconds of a tone, encoded the way the recorder does it.
    private func part() throws -> URL {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appending(path: "tone.part.aac")
        let file = try AVAudioFile(forWriting: url, settings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC, AVAudioFileTypeKey: kAudioFileAAC_ADTSType, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 1,
            AVEncoderBitRateKey: 128_000,
        ])
        let format = file.processingFormat
        let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 96_000))
        buffer.frameLength = 96_000
        let samples = try #require(buffer.floatChannelData?[0])
        for index in 0..<96_000 { samples[index] = sin(Float(index) * 2 * .pi * 440 / 48_000) * 0.4 }
        try file.write(from: buffer)
        return url
    }

    @Test func aWholeRecording() async throws {
        let part = try part(), whole = folder.appending(path: "tone.m4a")
        let seconds = try #require(try await RecordingFiles.wrap(part, into: whole))
        #expect(abs(seconds - 2) < 0.1)
        #expect(try AVAudioPlayer(contentsOf: whole).duration > 1.9)
        #expect(try Data(contentsOf: whole).prefix(12).suffix(8).starts(with: Data("ftyp".utf8)))
    }

    /// iOS closed the app in the middle of a write: up to there everything is still in it.
    @Test func oneThatWasCutOff() async throws {
        let part = try part(), whole = folder.appending(path: "cut.m4a")
        let data = try Data(contentsOf: part)
        try data.prefix(data.count / 2 + 7).write(to: part)
        let seconds = try #require(try await RecordingFiles.wrap(part, into: whole))
        #expect(seconds > 0.8 && seconds < 1.3)
    }

    /// Not taken for an empty one, which would be deleted.
    @Test func whatCantBeReadIsAnError() async throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let odd = folder.appending(path: "odd.part.aac"), whole = folder.appending(path: "odd.m4a")
        try Data(repeating: 0x20, count: 5000).write(to: odd)
        await #expect(throws: (any Error).self) { try await RecordingFiles.wrap(odd, into: whole) }
        #expect(!FileManager.default.fileExists(atPath: whole.path))
    }

    /// The recorder's own sound, 48 kHz and one channel, in the standard's words.
    @Test func whatAPlayerHasToKnow() {
        let about = RecordingFiles.about(rate: 48_000, channels: 1)
        #expect(about.count == 39 && about.prefix(5) == [3, 0x80, 0x80, 0x80, 34])
        #expect(about[31...32] == [0x11, 0x88], "AAC LC, 48 kHz, mono")
        #expect(RecordingFiles.about(rate: 44_100, channels: 2)[31...32] == [0x12, 0x10])
    }

    @Test func nothingInIt() async throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let empty = folder.appending(path: "empty.part.aac")
        try Data().write(to: empty)
        #expect(try await RecordingFiles.wrap(empty, into: folder.appending(path: "empty.m4a")) == nil)
    }

    @Test func theCoreGetsOnlyRecordings() throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let name = "Recording 2026-10-07 14.32 (2).m4a"
        try Data("whole".utf8).write(to: folder.appending(path: name))
        let address = RecordingFiles.address(name)
        #expect(RecordingFiles.name(address) == name)
        let descriptor = try #require(RecordingFiles.open(address, in: folder))
        #expect(FileHandle(fileDescriptor: descriptor, closeOnDealloc: true).readDataToEndOfFile() == Data("whole".utf8))
        for wrong in ["nectarlink-rec:..%2Fsecret", "nectarlink-rec:.hidden", "nectarlink-rec:", "nectarlink-out:x/1", "nectarlink-rec:gone.m4a"] {
            #expect(RecordingFiles.open(wrong, in: folder) == nil)
        }
    }

    @Test func iOSTellsWhatHappened() {
        let ended: [AnyHashable: Any] = [
            AVAudioSessionInterruptionTypeKey: AVAudioSession.InterruptionType.ended.rawValue,
            AVAudioSessionInterruptionOptionKey: AVAudioSession.InterruptionOptions.shouldResume.rawValue,
        ]
        #expect(SoundSession.interruption(ended) == .over(goesOn: true))
        #expect(SoundSession.interruption([AVAudioSessionInterruptionTypeKey: AVAudioSession.InterruptionType.ended.rawValue]) == .over(goesOn: false))
        #expect(SoundSession.interruption([AVAudioSessionInterruptionTypeKey: AVAudioSession.InterruptionType.began.rawValue]) == .interrupted)
        #expect(SoundSession.interruption(nil) == nil)
    }
}
