// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Synchronization
import Testing
@testable import NectarlinkShared

/// A PC at the other end that takes everything, or breaks off where it's told to.
private final class FakeLine: DirectLine {
    struct State {
        var log: [String] = []
        /// The call that fails, counted from 0.
        var breaksAt: Int?
        /// Files stay on their way until it's stopped.
        var hangs = false
        var isStopped = false
    }

    struct Broken: Error {}
    let state = Mutex(State())

    init(breaksAt: Int? = nil, hangs: Bool = false) {
        state.withLock { ($0.breaksAt, $0.hangs) = (breaksAt, hangs) }
    }

    private func note(_ call: String) throws {
        try state.withLock { state in
            if state.breaksAt == state.log.count { throw Broken() }
            state.log.append(call)
        }
    }

    func send(files: [DirectSend.File], id: String, progress: @escaping @Sendable (Double) -> Void) async throws {
        while state.withLock({ $0.hangs && !$0.isStopped }) { try? await Task.sleep(for: .milliseconds(5)) }
        if state.withLock({ $0.isStopped }) { throw Broken() }
        progress(0.5)
        try note("files \(files.map { "\($0.folder.map { $0 + "/" } ?? "")\($0.name)" }.joined(separator: ",")) \(id)")
    }
    func send(text: String, id: String) async throws { try note("text \(text) \(id)") }
    func send(link: String, title: String, id: String) async throws { try note("link \(link) \(id)") }
    func stop() { state.withLock { $0.isStopped = true } }
    func close() async { state.withLock { $0.log.append("closed") } }
    var log: [String] { state.withLock { $0.log } }
}

@Suite struct DirectSendTests {
    let outbox: Outbox
    let id: UUID

    init() throws {
        let group = FileManager.default.temporaryDirectory.appending(path: "direct-\(UUID().uuidString)", directoryHint: .isDirectory)
        outbox = Outbox(group: group)
        var draft = try outbox.begin(pc: "pc", source: .share)
        try draft.add(text: "hello", fileName: "Text.txt")
        try draft.add(data: Data("photo".utf8), name: "IMG_1.HEIC", type: "public.heic")
        draft.add(link: URL(string: "https://nectarlink.org")!)
        try draft.commit()
        id = draft.id
    }

    private func left() -> (isWaiting: Bool, through: Set<Int>) {
        guard let entry = outbox.waiting().first else { return (false, []) }
        return (true, Outbox.through(in: entry.folder))
    }

    @Test func everythingGoesOnceAndNothingStays() async throws {
        let line = FakeLine(), claim = try #require(outbox.claim(id)), seen = Mutex<[Double]>([])
        #expect(await DirectSend.run(claim, over: line) { part in seen.withLock { $0.append(part) } } == .sent)
        #expect(line.log == ["files IMG_1.HEIC app_\(id)", "text hello \(id)/0", "link https://nectarlink.org \(id)/2", "closed"])
        #expect(seen.withLock { $0 } == [0.5])
        #expect(!left().isWaiting && !outbox.takeBack())
    }

    @Test(arguments: [(0, []), (1, [1]), (2, [0, 1])] as [(Int, Set<Int>)]) func brokenOffTheAppGetsTheRest(at call: Int, through: Set<Int>) async throws {
        let line = FakeLine(breaksAt: call), claim = try #require(outbox.claim(id))
        #expect(await DirectSend.run(claim, over: line) { _ in } == .left)
        #expect(left().isWaiting && left().through == through)
        #expect(line.log.last == "closed")
    }

    @Test func takenOverByTheAppItStops() async throws {
        let line = FakeLine(hangs: true), claim = try #require(outbox.claim(id))
        let sending = Task { await DirectSend.run(claim, over: line, beatEvery: .milliseconds(10)) { _ in } }
        // As if it had slept for a minute: the app takes the item.
        #expect(!outbox.takeBack(now: .now.addingTimeInterval(60)))
        #expect(await sending.value == .left)
        #expect(line.state.withLock { $0.isStopped })
        #expect(outbox.waiting().map(\.id) == [id])
    }

    @Test func cancelledItGoesBack() async throws {
        let line = FakeLine(hangs: true), claim = try #require(outbox.claim(id))
        let sending = Task { await DirectSend.run(claim, over: line) { _ in } }
        try await Task.sleep(for: .milliseconds(30))
        sending.cancel()
        #expect(await sending.value == .left)
        #expect(left().isWaiting)
    }
}
