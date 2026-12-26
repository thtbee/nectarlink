// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CryptoKit
import Foundation
import NectarlinkCore
import NectarlinkShared
import Testing
@testable import NectarLink

/// Files to and from a real PC, through the real core: the command-line client on this Mac,
/// which `ios/scripts/files-pc.sh` runs. The simulator reads the Mac's files, so what
/// arrived is compared byte by byte.
@MainActor
@Suite("Real transfers", .serialized)
struct RealTransferTests {
    nonisolated static let pcFolder = ProcessInfo.processInfo.environment["NL_FILES_PC"].map { URL(filePath: $0, directoryHint: .isDirectory) }

    /// One story, because a pairing link works once and what comes later builds on it.
    @Test(.enabled(if: pcFolder != nil, "needs ios/scripts/test.sh"), .timeLimit(.minutes(5)))
    func filesGoBothWaysAndSurviveBeingStopped() async throws {
        let mac = try #require(Self.pcFolder)
        let arrived = mac.appending(path: "files", directoryHint: .isDirectory)
        let link = try await wait("the PC's link", within: .seconds(60)) { try? String(contentsOf: mac.appending(path: "link"), encoding: .utf8) }
        let phone = try Phone()
        defer { phone.remove() }
        try await phone.open()
        try await phone.node.pairingJoin(link: link.trimmingCharacters(in: .whitespacesAndNewlines))
        let pc = try await wait("connected") { phone.model.pcs.first(where: \.isConnected) }
        #expect(pc.name == "Files PC")

        // Files and a folder, read where they are.
        let one = try phone.make("One ü.txt", "one"), trip = phone.folder.appending(path: "Trip", directoryHint: .isDirectory)
        _ = try phone.make("Trip/Day 1/two.txt", "two")
        let first = phone.center.send(files: [one, trip], to: pc.id)
        try await phone.done(first)
        #expect(try String(contentsOf: arrived.appending(path: "One ü.txt"), encoding: .utf8) == "one")
        #expect(try String(contentsOf: arrived.appending(path: "Trip/Day 1/two.txt"), encoding: .utf8) == "two")
        try await wait("nothing is left of it") { phone.sources.all().isEmpty ? true : nil }

        // From the share sheet, with the app running: the knock is enough.
        var draft = try phone.outbox.begin(pc: pc.id, source: .share)
        try draft.add(file: phone.make("shared", "shared photo"), name: "IMG_1.HEIC", type: "public.heic", move: true)
        try draft.add(text: "shared text", fileName: "Text.txt")
        try draft.commit()
        DarwinSignal.outbox.post()
        try await wait("the share is sent") { phone.outbox.state(of: draft.id)?.state == .sent ? true : nil }
        #expect(try String(contentsOf: arrived.appending(path: "IMG_1.HEIC"), encoding: .utf8) == "shared photo")
        try await wait("the text is there") {
            (try? String(contentsOf: arrived.appending(path: "clipboard.txt"), encoding: .utf8))?.contains("shared text") == true ? true : nil
        }

        // From the PC, twice under one name: both are kept.
        let fromPC = mac.appending(path: "Report.txt")
        for (number, text) in ["first", "second"].enumerated() {
            try Data(text.utf8).write(to: fromPC)
            try await order([fromPC], number: number, on: mac)
        }
        // The PC hears that it arrived a moment before the list here has it.
        let items = try await wait("both are listed with their PC") { () -> [ReceivedItem]? in
            guard let items = phone.received.items, items.count == 2, items.allSatisfy({ $0.pc != nil }) else { return nil }
            return items
        }
        #expect(Set(items.map(\.name)) == ["Report.txt", "Report (2).txt"])
        #expect(items.allSatisfy { $0.pc == "Files PC" })
        #expect(try String(contentsOf: phone.downloads.appending(path: "Report (2).txt"), encoding: .utf8) == "second")

        // A large one, and the app is stopped in the middle: it goes on where it was.
        let large = try phone.makeLarge("large.bin", megabytes: 600)
        let digest = try Self.digest(large)
        let job = phone.center.send(files: [large], to: pc.id)
        let id = try await wait("handed over") { job.transfer }
        let before = try await wait("it moves", within: .seconds(60)) { () -> UInt64? in
            guard let transfer = phone.model.transfers.first(where: { $0.id == id }) else { return nil }
            guard !transfer.isOver else { return 0 }
            return transfer.status == .running && transfer.done > 250_000_000 ? transfer.done : nil
        }
        #expect(before > 0, "it was over before it could be stopped: make it larger")
        try await phone.node.shutdown()
        try await phone.open()
        try await wait("it's known as paused, or goes on already") {
            phone.center.paused.contains(id) || phone.model.transfers.contains { $0.id == id } ? true : nil
        }
        var lowest = UInt64.max
        try await wait("the rest arrives", within: .seconds(120)) { () -> Bool? in
            guard let transfer = phone.model.transfers.first(where: { $0.id == id }) else { return nil }
            if transfer.status == .running, transfer.done > 0 { lowest = min(lowest, transfer.done) }
            if case .failed(let reason) = transfer.status { Issue.record("failed: \(reason)") }
            return transfer.isOver ? true : nil
        }
        // The PC goes on from what it had saved, which is a little less than what had been sent.
        #expect(lowest >= before / 2, "it began again from the start")
        #expect(phone.center.paused.isEmpty)
        #expect(try Self.digest(arrived.appending(path: "large.bin")) == digest)

        // Cancelled in the middle: the PC keeps nothing of it.
        let gone = phone.center.send(files: [try phone.makeLarge("cancelled.bin", megabytes: 600)], to: pc.id)
        let goneID = try await wait("handed over") { gone.transfer }
        try await wait("it moves", within: .seconds(60)) {
            phone.model.transfers.first { $0.id == goneID }.flatMap { $0.status == .running && $0.done > 0 ? true : nil }
        }
        phone.center.cancel(gone)
        try await wait("cancelled") { phone.model.transfers.first { $0.id == goneID }?.status == .cancelled ? true : nil }
        try await wait("nothing is left of it") { phone.sources.all().isEmpty ? true : nil }
        #expect(!FileManager.default.fileExists(atPath: arrived.appending(path: "cancelled.bin").path))

        try await phone.node.shutdown()
    }

    /// Has the PC send files, and waits until it says they arrived.
    private func order(_ files: [URL], number: Int, on mac: URL) async throws {
        let place = mac.appending(path: "send/\(number)")
        try Data((files.map(\.path).joined(separator: "\n") + "\n").utf8).write(to: place.appendingPathExtension("part"))
        try FileManager.default.moveItem(at: place.appendingPathExtension("part"), to: place.appendingPathExtension("order"))
        let sent = try await wait("the PC sent it", within: .seconds(60)) { () -> Bool? in
            if FileManager.default.fileExists(atPath: place.appendingPathExtension("done").path) { return true }
            return FileManager.default.fileExists(atPath: place.appendingPathExtension("failed").path) ? false : nil
        }
        #expect(sent)
    }

    private static func digest(_ url: URL) throws -> SHA256.Digest {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hash = SHA256()
        while let piece = try handle.read(upToCount: 8 << 20), !piece.isEmpty { hash.update(data: piece) }
        return hash.finalize()
    }
}

struct WaitedTooLong: Error, CustomStringConvertible {
    let what: String
    var description: String { "timed out: \(what)" }
}

@MainActor
@discardableResult
private func wait<T>(_ what: String, within limit: Duration = .seconds(30), _ get: @MainActor () throws -> T?) async throws -> T {
    let end = ContinuousClock.now + limit
    while true {
        if let value = try get() { return value }
        guard ContinuousClock.now < end else { throw WaitedTooLong(what: what) }
        try await Task.sleep(for: .milliseconds(5))
    }
}

/// The app's parts for files around a real core, in folders of its own.
@MainActor
private final class Phone {
    let folder: URL
    let downloads: URL
    let outbox: Outbox
    private(set) var sources: OutgoingSources
    let received: ReceivedStore
    private let defaults: UserDefaults
    private let key = SymmetricKey(size: .bits256)
    private(set) var model: AppModel
    private(set) var center: TransferCenter
    private var running: NectarlinkNode?

    var node: NectarlinkNode { get throws { try #require(running) } }

    init() throws {
        folder = try temporaryFolder()
        downloads = folder.appending(path: "Documents/Received", directoryHint: .isDirectory)
        outbox = Outbox(group: folder.appending(path: "group"))
        sources = OutgoingSources(root: folder.appending(path: "Outgoing"))
        received = ReceivedStore(root: downloads, notes: folder.appending(path: "received.json"))
        defaults = try #require(UserDefaults(suiteName: "phone-\(UUID().uuidString)"))
        model = AppModel(defaults: defaults)
        center = TransferCenter(sources: sources, outbox: outbox, received: received, defaults: defaults)
    }

    /// Starts the app's parts anew, as after a restart: only what's on disk is still there.
    func open() async throws {
        model = AppModel(defaults: defaults)
        let sources = OutgoingSources(root: folder.appending(path: "Outgoing"))
        self.sources = sources
        center = TransferCenter(
            sources: sources, outbox: outbox, received: received, defaults: defaults,
            makeRun: { FakeRun() }, isOnScreen: { true }, notify: { _, _ in }
        )
        let center = center
        center.attach(model, router: Router()) {}
        model.observe { event in
            switch event {
            case .transfer(let transfer): center.apply(transfer)
            case .queueChanged: center.queueChanged()
            default: break
            }
        }
        let options = NodeOptions(
            dataDir: folder.appending(path: "data").path(percentEncoded: false),
            device: DeviceInfo(name: "Files iPhone", kind: .phone, os: "ios", osVersion: "26.0", model: nil, accent: nil),
            appVersion: "0.1.7", power: .notApplicable, awayMode: false,
            downloadsDir: downloads.path(percentEncoded: false), copiedOnFrom: "", usbPort: nil, lanDiscovery: false
        )
        let bridge = model.bridge, protector = Protector(key: key)
        bridge.hold()
        let node = try await Task.detached {
            try NectarlinkNode.start(options: options, platform: FilePlatform(sources: sources), keyProtector: protector, listener: bridge)
        }.value
        running = node
        try await model.attach(node)
        center.nodeStarted()
    }

    func make(_ path: String, _ text: String) throws -> URL {
        let url = folder.appending(path: path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
        return url
    }

    /// Different all through, so a piece in the wrong place would show.
    func makeLarge(_ name: String, megabytes: Int) throws -> URL {
        let url = folder.appending(path: name)
        FileManager.default.createFile(atPath: url.path, contents: nil)
        let handle = try FileHandle(forWritingTo: url)
        var block = Data(count: 1 << 20)
        for number in 0..<megabytes {
            withUnsafeBytes(of: number) { block.replaceSubrange(0..<$0.count, with: $0) }
            try handle.write(contentsOf: block)
        }
        try handle.close()
        return url
    }

    func done(_ job: SendJob) async throws {
        try await wait("sent", within: .seconds(60)) { () -> Bool? in
            if case .failed(let why) = job.phase { throw WaitedTooLong(what: why) }
            guard let id = job.transfer, let transfer = model.transfers.first(where: { $0.id == id }) else { return nil }
            if case .failed(let reason) = transfer.status { throw WaitedTooLong(what: reason) }
            return transfer.isOver ? true : nil
        }
    }

    func remove() {
        try? FileManager.default.removeItem(at: folder)
    }

    private final class FilePlatform: Platform {
        let sources: OutgoingSources
        init(sources: OutgoingSources) { self.sources = sources }
        func openUri(uri: String) -> Int32? { sources.open(uri) }
    }

    private final class Protector: KeyProtector {
        let key: SymmetricKey
        init(key: SymmetricKey) { self.key = key }
        func protect(plaintext: Data) throws -> Data {
            guard let sealed = try AES.GCM.seal(plaintext, using: key).combined else { throw NectarlinkError.Internal(reason: "not sealed") }
            return sealed
        }
        func unprotect(ciphertext: Data) throws -> Data {
            try AES.GCM.open(AES.GCM.SealedBox(combined: ciphertext), using: key)
        }
    }
}
