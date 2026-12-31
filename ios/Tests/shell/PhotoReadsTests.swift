// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Photos
import Synchronization
import Testing
import UIKit
@testable import NectarLink

@Suite("Videos a PC plays")
struct PhotoReadsTests {
    /// Photos as it's made up here: what was asked of it, and how it answers.
    private final class Library: Sendable {
        struct State {
            var versions: [String: PhotoReads.Version] = ["a": .init()]
            var found: [String] = []
            var isBroken = false
            /// Only in iCloud: it doesn't come until it's stopped.
            var isFar = false
            var stopped = 0
        }

        let state = Mutex(State())
        let folder: URL
        let copies: Bool

        init(copies: Bool = false) throws {
            folder = try temporaryFolder()
            self.copies = copies
        }

        var found: [String] { state.withLock { $0.found } }
        var kept: [String] { (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [] }

        func reads(_ stay: PhotoReads.Stay = .init()) -> PhotoReads {
            PhotoReads(stay: stay, version: { id in self.state.withLock { $0.versions[id] } }, find: { id, stop in
                let (number, isBroken, isFar) = self.state.withLock { state in
                    state.found.append(id)
                    return (state.found.count, state.isBroken, state.isFar)
                }
                if isBroken { throw ReadFailure.Failed(reason: "no internet") }
                if isFar {
                    let over = DispatchSemaphore(value: 0)
                    stop.then { over.signal() }
                    over.wait()
                    self.state.withLock { $0.stopped += 1 }
                    throw CancellationError()
                }
                // Long enough for another read to come meanwhile.
                Thread.sleep(forTimeInterval: 0.05)
                let copy = self.folder.appending(path: "\(id)\(number)")
                if self.copies { try Data([1]).write(to: copy) }
                return .init(name: "IMG.MOV", path: copy.path(percentEncoded: false), copy: self.copies ? copy : nil)
            })
        }
    }

    private static let short = PhotoReads.Stay(fetching: .milliseconds(20), found: .milliseconds(40), copy: .milliseconds(40))

    /// The path of a read, on a thread that may block, as the core's.
    private func open(_ reads: PhotoReads, _ id: String = "a", isAllowed: Bool = true) async throws -> String? {
        try await Task.detached {
            guard case let .path(_, path, _) = try reads.open(id, isAllowed: isAllowed) else { return nil }
            return path
        }.value
    }

    @Test func manyReadsFindTheFileOnce() async throws {
        let library = try Library()
        let reads = library.reads()
        let paths = try await withThrowingTaskGroup(of: String?.self) { group in
            for _ in 0..<4 { group.addTask { try await open(reads) } }
            return try await group.reduce(into: Set<String?>()) { $0.insert($1) }
        }
        #expect(paths.count == 1 && paths.first != nil)
        for _ in 0..<4 { reads.over("a") }
        #expect(try await open(reads) == paths.first)
        #expect(library.found == ["a"])
    }

    @Test func whatNobodyReadsGoesAfterAWhile() async throws {
        let library = try Library(copies: true)
        let reads = library.reads(Self.short)
        let first = try await open(reads)
        #expect(library.kept == ["a1"])
        // Still being read: it stays.
        try await Task.sleep(for: .milliseconds(120))
        #expect(library.kept == ["a1"])
        #expect(try await open(reads) == first)
        reads.over("a")
        try await Task.sleep(for: .milliseconds(120))
        #expect(library.kept == ["a1"])
        reads.over("a")
        try await eventually { library.kept.isEmpty }
        _ = try await open(reads)
        #expect(library.kept == ["a2"])
    }

    @Test func aVideoOnItsWayStopsWhenNoPCWaits() async throws {
        let library = try Library()
        library.state.withLock { $0.isFar = true }
        let reads = library.reads(Self.short)
        let both = [Task { try await open(reads) }, Task { try await open(reads) }]
        try await eventually { library.found == ["a"] }
        try await Task.sleep(for: .milliseconds(50))
        // One PC still waits.
        reads.over("a")
        try await Task.sleep(for: .milliseconds(100))
        #expect(library.state.withLock { $0.stopped } == 0)
        reads.over("a")
        for read in both { await #expect(throws: CancellationError.self) { try await read.value } }
        #expect(library.state.withLock { $0.stopped } == 1)
        library.state.withLock { $0.isFar = false }
        #expect(try await open(reads) != nil)
    }

    /// The core says a read is over on another thread than it asks for the file on.
    @Test func aReadThatEndedBeforeItBeganLeavesNothing() async throws {
        let library = try Library(copies: true)
        let reads = library.reads(Self.short)
        reads.over("a")
        reads.over("a")
        for _ in 0..<2 { await #expect(throws: CancellationError.self) { try await open(reads) } }
        #expect(library.found.isEmpty)
        // The next one is an ordinary read, counted from zero.
        #expect(try await open(reads) != nil)
        try await Task.sleep(for: .milliseconds(120))
        #expect(library.kept == ["a1"])
        reads.over("a")
        try await eventually { library.kept.isEmpty }
    }

    /// The same while another PC reads that video: only one of the two is taken off.
    @Test func aReadThatEndedEarlyDoesntEndAnother() async throws {
        let library = try Library(copies: true)
        let reads = library.reads(Self.short)
        #expect(try await open(reads) != nil)
        reads.over("a")
        #expect(try await open(reads) != nil)
        try await Task.sleep(for: .milliseconds(120))
        #expect(library.kept.count == 1)
        reads.over("a")
        try await eventually { library.kept.isEmpty }
    }

    @Test func anEditedVideoIsAnotherFile() async throws {
        let library = try Library(copies: true)
        let reads = library.reads()
        let before = try await open(reads)
        reads.over("a")
        library.state.withLock { $0.versions["a"] = .init(changed: .now) }
        #expect(try await open(reads) != before)
        #expect(library.kept == ["a2"])
    }

    @Test func aVideoThatsGoneOrNotSharedAnyMoreIsntRead() async throws {
        let library = try Library(copies: true)
        let reads = library.reads()
        #expect(try await open(reads, "none") == nil)
        #expect(library.found.isEmpty)
        #expect(try await open(reads) != nil)
        #expect(try await open(reads, isAllowed: false) == nil)
        #expect(library.kept.isEmpty)
        #expect(try await open(reads) != nil)
        library.state.withLock { $0.versions = [:] }
        #expect(try await open(reads) == nil)
        #expect(library.kept.isEmpty)
    }

    @Test func aReadThatFailedIsTriedAgain() async throws {
        let library = try Library()
        let reads = library.reads()
        library.state.withLock { $0.isBroken = true }
        await #expect(throws: ReadFailure.self) { try await open(reads) }
        reads.over("a")
        library.state.withLock { $0.isBroken = false }
        #expect(try await open(reads) != nil)
        #expect(library.found == ["a", "a"])
    }

    @Test func onlyAFewAreKept() async throws {
        let library = try Library(copies: true)
        let reads = library.reads()
        let ids = ["a", "b", "c", "d", "e", "f"]
        library.state.withLock { state in for id in ids { state.versions[id] = .init() } }
        for id in ids {
            _ = try await open(reads, id)
            // "a" is still being read, so it's never the one that goes.
            if id != "a" { reads.over(id) }
        }
        #expect(library.kept.sorted() == ["a1", "d4", "e5", "f6"])
    }

    // MARK: With Photos itself

    /// `test.sh` lets the app see the simulator's photos.
    private static let hasPhotos = ProcessInfo.processInfo.environment["NL_PHOTOS"] != nil

    private final class Marker {}

    private func save(_ add: @escaping @Sendable () -> PHAssetChangeRequest?) async throws -> String {
        let made = Mutex<String?>(nil)
        try await PHPhotoLibrary.shared().performChanges {
            let id = add()?.placeholderForCreatedAsset?.localIdentifier
            made.withLock { $0 = id }
        }
        return try PhotoLibrary.id(#require(made.withLock { $0 }))
    }

    @Test(.enabled(if: hasPhotos)) func aVideoIsReadWherePhotosHasIt() async throws {
        #expect(PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized)
        let clip = try #require(Bundle(for: Marker.self).url(forResource: "iphone-h264", withExtension: "mov"))
        let id = try await save { PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: clip) }
        let exports = try temporaryFolder()
        let library = PhotoLibrary(exports: exports)
        let bytes = try Data(contentsOf: clip)

        let read = { try await Task.detached { try library.openToRead(id, stop: .init()) }.value }
        let first = try await read(), second = try await read()
        #expect(first.copy == nil && first.access != nil && first.name.lowercased().hasSuffix(".mov"))
        #expect(try Data(contentsOf: URL(filePath: first.path)) == bytes)
        #expect(try FileManager.default.contentsOfDirectory(atPath: exports.path).isEmpty)
        // The PC takes it for another video when one of these differs.
        let facts = { (file: PhotoReads.File) in
            let facts = try FileManager.default.attributesOfItem(atPath: file.path)
            return [facts[.size] as? NSObject, facts[.modificationDate] as? NSObject]
        }
        #expect(try facts(first) == facts(second))
        #expect(library.version(id) == PhotoReads.Version(changed: nil))
        // What `photos.get` sends is the same.
        guard case let .path(name, path, _) = await Task.detached(operation: { library.open(id, shows: []) }).value else {
            Issue.record("it isn't sent")
            return
        }
        #expect(try name == first.name && Data(contentsOf: URL(filePath: path)) == bytes)
        let item = try #require(try library.list(album: nil, before: nil, beforeID: "", limit: 50).first { $0.id == id })
        #expect(item.duration.map { (900...1_100).contains($0) } == true)
    }

    @Test(.enabled(if: hasPhotos)) func aCopyLooksTheSameEachTimeAndCanBeStopped() async throws {
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 40, height: 30)).image { context in
            UIColor.orange.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 40, height: 30))
        }
        let file = try temporaryFolder().appending(path: "IMG_1.jpg")
        try #require(picture.jpegData(compressionQuality: 0.9)).write(to: file)
        let id = try await save { PHAssetChangeRequest.creationRequestForAssetFromImage(atFileURL: file) }
        let exports = try temporaryFolder()
        let library = PhotoLibrary(exports: exports)
        let read = { (stop: PhotoReads.Stop) in try await Task.detached { try library.openToRead(id, stop: stop) }.value }
        let first = try await read(.init()), second = try await read(.init())
        #expect(first.copy != nil && first.path != second.path)
        let dates = try [first, second].map { try FileManager.default.attributesOfItem(atPath: $0.path)[.modificationDate] as? Date }
        #expect(dates[0] != nil && dates[0] == dates[1])
        #expect(try Data(contentsOf: URL(filePath: first.path)) == Data(contentsOf: file))
        let stopped = PhotoReads.Stop()
        stopped.stop()
        let before = try FileManager.default.contentsOfDirectory(atPath: exports.path).count
        _ = try? await read(stopped)
        #expect(try FileManager.default.contentsOfDirectory(atPath: exports.path).count == before)
        #expect(library.version("none") == nil)
    }
}
