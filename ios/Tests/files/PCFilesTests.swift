// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// A PC that shares folders: what it lists, and files that arrive when the test says so.
private final class SharingNode: NectarlinkNode, @unchecked Sendable {
    let folders = Mutex<[String: Result<[RemoteStorageEntry], NectarlinkError>]>([:])
    let saves = Mutex<[(path: String, folder: String)]>([])
    let cancelled = Mutex<[String]>([])
    let refusal = Mutex<NectarlinkError?>(nil)

    convenience init() { self.init(noHandle: .init()) }

    override func listRemoteStorage(peer: String, path: String) throws -> [RemoteStorageEntry] {
        try folders.withLock { $0[path] ?? .failure(.NotFound) }.get()
    }

    override func saveRemoteStorage(peer: String, remotePath: String, saveDir: String) async throws -> String {
        if let error = refusal.withLock({ $0 }) { throw error }
        return saves.withLock { saves in
            saves.append((remotePath, saveDir))
            return "t\(saves.count)"
        }
    }

    override func cancelTransfer(transferId: String) { cancelled.withLock { $0.append(transferId) } }
}

@MainActor
@Suite("PC files")
struct PCFilesTests {
    private let node = SharingNode()
    private let model: AppModel
    private let folder: URL
    private let fetcher: PCFileFetcher
    private let center: TransferCenter

    init() throws {
        folder = try temporaryFolder()
        model = makeModel()
        model.preview(node, pcs: [PC(id: "pc", name: "Studio PC", connection: .connected(.init()))])
        fetcher = PCFileFetcher(
            copies: folder.appending(path: PCFileFetcher.folderName, directoryHint: .isDirectory),
            kept: folder.appending(path: "Received", directoryHint: .isDirectory)
        )
        center = TransferCenter(
            sources: OutgoingSources(root: folder.appending(path: "Outgoing")), outbox: nil,
            received: ReceivedStore(root: folder.appending(path: "Received"), notes: folder.appending(path: "received.json")),
            defaults: UserDefaults(suiteName: "test-\(UUID().uuidString)") ?? .standard, makeRun: { FakeRun() }, isOnScreen: { true }, notify: { _, _ in }
        )
        center.attach(model, router: Router()) {}
    }

    private static func entry(_ name: String, _ kind: String = "file", in folder: String = "Documents", size: UInt64 = 10) -> RemoteStorageEntry {
        RemoteStorageEntry(name: name, path: folder.isEmpty ? name : "\(folder)/\(name)", kind: kind, size: size, modified: 1_750_000_000_000)
    }

    private static func file(_ name: String, size: Int64 = 10) -> PCFolder.Item {
        PCFolder.Item(path: "Documents/\(name)", name: name, isFolder: false, size: size, modified: nil)
    }

    private func transfer(_ id: String, _ status: TransferStatus) -> Transfer {
        Transfer(
            id: id, deviceId: "pc", direction: .incoming, names: ["x"], files: 1, total: 10, done: 5, status: status, recording: false,
            markers: [], openOnArrival: false, shareOnArrival: false
        )
    }

    private func wait(_ what: Comment, _ done: () -> Bool) async throws {
        for _ in 0..<300 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(done(), what)
    }

    // MARK: A folder

    @Test func foldersComeFirstThenNamesAsPeopleCount() {
        let items = PCFolder.items(
            [Self.entry("Page 10.txt"), Self.entry("page 2.txt"), Self.entry("Zoo", "dir"), Self.entry("Page 2.txt"), Self.entry("Page 10.txt")],
            in: "Documents"
        )
        #expect(items.first?.name == "Zoo" && items.first?.isFolder == true)
        #expect(items.last?.name == "Page 10.txt")
        // What a PC says twice is there once.
        #expect(items.count == 4)
        #expect(Set(items.map(\.id)).count == items.count)
    }

    @Test func aMissingPathIsMadeFromTheFolder() {
        let bare = RemoteStorageEntry(name: "a.txt", path: "", kind: "file", size: .max, modified: 0)
        let item = PCFolder.items([bare, RemoteStorageEntry(name: "", path: "", kind: "file", size: 0, modified: 0)], in: "Downloads")
        #expect(item.map(\.path) == ["Downloads/a.txt"])
        #expect(item[0].size == .max && item[0].modified == nil)
        #expect(PCFolder.items([bare], in: "").map(\.path) == ["a.txt"])
    }

    @Test func eachRefusalIsToldApart() {
        #expect(PCFolder.trouble(for: NectarlinkError.Denied) == .notShared)
        #expect(PCFolder.trouble(for: NectarlinkError.Offline) == .offline)
        #expect(PCFolder.trouble(for: NectarlinkError.Unsupported) == .tooOld)
        #expect(PCFolder.trouble(for: NectarlinkError.NotFound) == .gone)
        #expect(PCFolder.trouble(for: CocoaError(.fileNoSuchFile)) == .other)
        #expect(PCFilesWords.advice(.notShared, pc: "Studio PC", isAway: false)?.contains("Studio PC") == true)
        let away = PCFilesWords.advice(.notShared, pc: "Studio PC", isAway: true) ?? "", here = PCFilesWords.advice(.notShared, pc: "Studio PC", isAway: false) ?? ""
        #expect(away.count > here.count && away.hasPrefix(here))
        #expect(PCFilesWords.advice(.gone, pc: "Studio PC", isAway: true) == nil)
    }

    @Test func whatWasThereStaysWhenThePCGoesAway() async {
        let page = PCFolder(pc: "pc", path: "Documents")
        node.folders.withLock { $0["Documents"] = .success([Self.entry("a.txt"), Self.entry("b.pdf")]) }
        await page.load(model)
        #expect(page.items?.count == 2 && page.trouble == nil && !page.isLoading)
        #expect(page.shown("PDF").map(\.name) == ["b.pdf"])
        node.folders.withLock { $0["Documents"] = .failure(.Offline) }
        await page.load(model)
        #expect(page.items?.count == 2 && page.trouble == .offline && !page.isLoading)
        node.folders.withLock { $0["Documents"] = .success([]) }
        await page.load(model)
        #expect(page.items?.isEmpty == true && page.trouble == nil)
    }

    // MARK: Files

    @Test func anOpenedFileIsACopyThatGoesAgain() async throws {
        fetcher.open(Self.file("a.txt"), on: "pc", model)
        #expect(fetcher.opening?.item.name == "a.txt")
        try await wait("the PC was asked") { fetcher.opening?.transfer == "t1" }
        let place = try #require(node.saves.withLock { $0.first })
        #expect(place.path == "Documents/a.txt")
        let copy = URL(filePath: place.folder, directoryHint: .isDirectory).appending(path: "a.txt")
        try Data("milk".utf8).write(to: copy)
        let done = transfer("t1", .done(saved: [copy.path]))
        model.apply([.transfer(transfer: done)])
        center.apply(done)
        try await wait("it opens") { fetcher.opened != nil }
        #expect(fetcher.opened?.path == copy.path && fetcher.opening == nil)
        // It isn't a received file.
        await center.received.reload()
        #expect(center.received.items?.isEmpty == true)
        fetcher.close()
        #expect(!FileManager.default.fileExists(atPath: place.folder))
    }

    @Test func aCopyIsToldFromAReceivedFile() {
        #expect(PCFileFetcher.isOnlyToLookAt(["/private/var/tmp/\(PCFileFetcher.folderName)/1/a.txt"]))
        #expect(!PCFileFetcher.isOnlyToLookAt(["/var/mobile/Documents/Received/\(PCFileFetcher.folderName).txt"]))
        #expect(!PCFileFetcher.isOnlyToLookAt([]))
    }

    @Test func cancellingStopsThePCAndLeavesNothing() async throws {
        fetcher.open(Self.file("large.mov"), on: "pc", model)
        try await wait("it began") { fetcher.opening?.transfer == "t1" }
        model.apply([.transfer(transfer: transfer("t1", .running))])
        fetcher.cancelOpening()
        #expect(fetcher.opening == nil)
        try await wait("the PC heard") { node.cancelled.withLock { $0 } == ["t1"] }
        let place = try #require(node.saves.withLock { $0.first?.folder })
        #expect(!FileManager.default.fileExists(atPath: place))
        #expect(fetcher.problem == nil && fetcher.opened == nil)
    }

    @Test func openingAnotherGivesUpTheFirst() async throws {
        fetcher.open(Self.file("one.pdf"), on: "pc", model)
        try await wait("the first began") { fetcher.opening?.transfer == "t1" }
        fetcher.open(Self.file("two.pdf"), on: "pc", model)
        try await wait("the second began") { fetcher.opening?.transfer == "t2" }
        try await wait("the first was stopped") { node.cancelled.withLock { $0 } == ["t1"] }
        #expect(fetcher.opening?.item.name == "two.pdf")
        fetcher.cancelOpening()
    }

    @Test func aFailureIsSaidOnce() async throws {
        fetcher.open(Self.file("a.txt"), on: "pc", model)
        try await wait("it began") { fetcher.opening?.transfer == "t1" }
        model.apply([.transfer(transfer: transfer("t1", .failed(reason: "noSpace")))])
        try await wait("it's said") { fetcher.problem != nil }
        #expect(fetcher.problem == "Not enough space on this iPhone.")
        #expect(fetcher.opening == nil && fetcher.opened == nil)

        node.refusal.withLock { $0 = .Denied }
        fetcher.open(Self.file("b.txt"), on: "pc", model)
        #expect(fetcher.problem == nil)
        try await wait("a refusal too") { fetcher.problem != nil }
    }

    @Test func aDownloadGoesToReceivedAndIsShownOnItsLine() async throws {
        let item = Self.file("Report.pdf", size: 90_000_000)
        #expect(await fetcher.keep(item, on: "pc", model, center: center))
        #expect(node.saves.withLock { $0.first?.folder.contains("/Received") } == true)
        #expect(fetcher.transfer(of: item, on: "pc", in: model) == nil)
        // It begins to move: the core tells both.
        model.apply([.transfer(transfer: transfer("t1", .running))])
        center.apply(transfer("t1", .running))
        #expect(fetcher.transfer(of: item, on: "pc", in: model)?.id == "t1")
        #expect(fetcher.transfer(of: item, on: "other", in: model) == nil)
        // Asked for by a tap, so a large one may go on when the app is left.
        #expect(center.wantedIDs.contains("t1") && center.isContinuing)

        node.refusal.withLock { $0 = .Offline }
        let kept = await fetcher.keep(Self.file("b.pdf"), on: "pc", model, center: center)
        #expect(!kept && fetcher.problem != nil && fetcher.asked.isEmpty)
    }
}
