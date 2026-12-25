// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

@Suite("Play on phone")
struct WatchTests {
    private final class File: Sendable {
        let bytes: Data
        let reads = Mutex<[UInt64]>([])
        let failures = Mutex(0)

        init(_ count: Int) { bytes = Data((0..<count).map { UInt8(truncatingIfNeeded: $0 &* 31 &+ $0 >> 8) }) }

        var reader: PieceReader {
            PieceReader(size: UInt64(bytes.count)) { [self] offset, length in
                reads.withLock { $0.append(offset) }
                let fails = failures.withLock { count in
                    defer { count = max(count - 1, 0) }
                    return count > 0
                }
                if fails { throw NectarlinkError.Offline }
                return bytes.subdata(in: Int(offset)..<Int(offset + length))
            }
        }
    }

    @Test("a file comes in pieces, a few ahead, each read once")
    func pieces() async throws {
        let piece = Int(PieceReader.piece)
        let file = File(2 * piece + 100)
        let reader = file.reader
        #expect(try await reader.data(at: 10, length: 50) == file.bytes.subdata(in: 10..<60))
        #expect(try await reader.data(at: UInt64(piece - 10), length: 50).count == 10, "never across a piece")
        #expect(try await reader.data(at: UInt64(2 * piece + 90), length: 50) == file.bytes.suffix(10))
        #expect(try await reader.data(at: UInt64(2 * piece + 100), length: 50).isEmpty)
        #expect(file.reads.withLock { $0.sorted() } == [0, UInt64(piece), UInt64(2 * piece)])
    }

    @Test("what failed is read once more, and an error that stays is told")
    func failures() async throws {
        let file = File(1000)
        file.failures.withLock { $0 = 1 }
        let reader = file.reader
        #expect(try await reader.data(at: 0, length: 10).count == 10)
        let broken = File(1000)
        broken.failures.withLock { $0 = 100 }
        let other = broken.reader
        await #expect(throws: NectarlinkError.self) { try await other.data(at: 0, length: 10) }
    }

    @Test("formats Apple's player knows play here, the others are streamed", arguments: [
        ("Film.MP4", true), ("clip.mov", true), ("film.mkv", false), ("web.webm", false), ("noname", false), ("a.b.m4v", true),
    ])
    func formats(name: String, plays: Bool) {
        var offer = WatchOffer(pc: "a", pcName: "PC", player: "vlc", title: "", file: WatchFileOffer(name: name, size: 10, positionMs: 0))
        #expect(offer.playsHere == plays)
        #expect(offer.shownTitle == name)
        offer.file?.size = 0
        #expect(!offer.playsHere)
        offer.file = nil
        #expect(!offer.playsHere && !offer.shownTitle.isEmpty)
    }
}
