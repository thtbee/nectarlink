// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// A core that writes down what's asked of it.
final class FakeNode: NectarlinkNode, @unchecked Sendable {
    let calls = Mutex<[String]>([])
    let devices = Mutex<[PairedDevice]>([])
    /// Holds `suspend` until `resume`, like a send that still goes.
    nonisolated(unsafe) var slowGoodbye = false
    private let goodbye = AsyncStream.makeStream(of: Void.self)

    convenience init(_ devices: [PairedDevice] = []) {
        self.init(noHandle: .init())
        self.devices.withLock { $0 = devices }
    }

    func note(_ call: String) { calls.withLock { $0.append(call) } }
    var noted: [String] { calls.withLock { $0 } }

    override func pairedDevices() throws -> [PairedDevice] { devices.withLock { $0 } }
    override func capabilities(id: String) throws -> [Feature] { [] }
    override func deckLayout(id: String) throws -> DeckLayout? { nil }
    override func deckState(id: String) throws -> DeckState? { nil }
    override func peerOffers(id: String, capability: String) throws -> Bool { false }
    override func replacedDevices() throws -> [ReplacedDevice] { [] }

    override func suspend(deadlineMs: UInt32) async {
        note("suspend")
        guard slowGoodbye else { return }
        for await _ in goodbye.stream { break }
    }

    override func resume() async {
        note("resume")
        goodbye.continuation.yield()
    }

    override func shutdown() async { note("shutdown") }

    /// What a visit finds, and whether it takes until `resume`.
    nonisolated(unsafe) var found: Result<Visit, NectarlinkError> = .failure(.Offline)
    nonisolated(unsafe) var slowVisit = false

    override func visit(id: String, withinMs: UInt32) async throws -> Visit {
        note("visit \(id)")
        if slowVisit {
            for await _ in goodbye.stream { break }
            throw NectarlinkError.Declined
        }
        return try found.get()
    }
}

@MainActor
@Suite("NodeLifecycle")
struct NodeLifecycleTests {
    let secrets = MemorySecrets()
    let vault: KeyVault
    let model = makeModel()
    let started = Counter()
    let setAside = Counter()

    final class Counter: Sendable {
        private let count = Mutex(0)
        var value: Int { count.withLock { $0 } }
        func up() { count.withLock { $0 += 1 } }
    }

    init() throws {
        vault = KeyVault(store: secrets, data: try temporaryFolder())
    }

    /// As on an iPhone where the core ran before.
    private func ranBefore() throws {
        _ = try vault.open()
        try Data("NLK1".utf8).write(to: vault.identity)
    }

    private func makeLifecycle(_ nodes: [FakeNode?]) -> NodeLifecycle {
        let left = Queue(nodes), started = started, setAside = setAside, identity = vault.identity
        return NodeLifecycle(
            model: model, vault: vault,
            engine: .init(
                start: { _ in
                    started.up()
                    guard let node = left.next() else { throw NectarlinkError.Internal(reason: "no core") }
                    try Data("NLK1".utf8).write(to: identity)
                    return node
                },
                setKeyAside: {
                    setAside.up()
                    try FileManager.default.removeItem(at: identity)
                },
                pause: .milliseconds(1)
            ),
            defaults: model.defaults
        )
    }

    /// What each start gives: a core, or nothing for a failure.
    final class Queue: Sendable {
        private let nodes: Mutex<[FakeNode?]>
        init(_ nodes: [FakeNode?]) { self.nodes = Mutex(nodes) }
        func next() -> FakeNode? { nodes.withLock { $0.isEmpty ? nil : $0.removeFirst() } }
    }

    @Test func aNewInstallStartsNothingUntilTheUserGoesOn() async throws {
        let node = FakeNode()
        let lifecycle = makeLifecycle([node])
        #expect(model.status == .idle)
        #expect(!lifecycle.mayStart)
        lifecycle.appeared()
        try await Task.sleep(for: .milliseconds(50))
        #expect(started.value == 0)

        try await lifecycle.begin()
        #expect(model.status == .running)
        #expect(model.node === node)
        #expect(lifecycle.mayStart)
    }

    @Test func startsOnScreenSleepsOffItAndWakesAgain() async throws {
        try ranBefore()
        let node = FakeNode([pairedDevice("a")])
        let lifecycle = makeLifecycle([node])
        lifecycle.appeared()
        try await eventually { model.status == .running }
        #expect(model.pcs.map(\.id) == ["a"])
        lifecycle.disappeared()
        try await eventually { node.noted == ["suspend"] }
        lifecycle.appeared()
        // Back before the goodbye is through, it's woken twice.
        try await eventually { node.noted.count >= 2 && model.status == .running }
        #expect(node.noted.dropFirst().allSatisfy { $0 == "resume" })
        #expect(started.value == 1)
        #expect(model.status == .running)
    }

    @Test func comingBackDuringTheGoodbyeWakesItAtOnce() async throws {
        try ranBefore()
        let node = FakeNode()
        node.slowGoodbye = true
        let lifecycle = makeLifecycle([node])
        lifecycle.appeared()
        try await eventually { model.status == .running }
        lifecycle.disappeared()
        try await eventually { node.noted == ["suspend"] }
        lifecycle.appeared()
        // Without the early `resume`, the goodbye would never end.
        try await eventually { node.noted.count >= 3 }
        #expect(node.noted.first == "suspend")
        #expect(node.noted.dropFirst().allSatisfy { $0 == "resume" })
        lifecycle.disappeared()
        try await eventually { node.noted.last == "suspend" }
    }

    @Test func quickChangesNeverStartTwoCores() async throws {
        try ranBefore()
        let node = FakeNode()
        let lifecycle = makeLifecycle([node, FakeNode()])
        for _ in 0..<20 {
            lifecycle.appeared()
            lifecycle.disappeared()
        }
        lifecycle.appeared()
        try await eventually { model.status == .running }
        try await Task.sleep(for: .milliseconds(50))
        #expect(started.value == 1)
        #expect(node.noted.last != "suspend")
    }

    @Test func aTransferKeepsItAwakeUntilItEnds() async throws {
        try ranBefore()
        let node = FakeNode()
        let lifecycle = makeLifecycle([node])
        var works = true
        lifecycle.holdsNodeAwake = { works }
        lifecycle.appeared()
        try await eventually { model.status == .running }
        lifecycle.disappeared()
        try await Task.sleep(for: .milliseconds(50))
        #expect(node.noted.isEmpty)
        works = false
        lifecycle.workEnded()
        try await eventually { node.noted == ["suspend"] }
    }

    /// iOS started the app for a backup, with nobody looking.
    @Test func timeFromIOSStartsItWithoutAScreen() async throws {
        try ranBefore()
        let node = FakeNode()
        let lifecycle = makeLifecycle([node])
        var works = true
        lifecycle.holdsNodeAwake = { works }
        await lifecycle.workBegan()
        #expect(model.node === node && node.noted.isEmpty)
        works = false
        lifecycle.workEnded()
        try await eventually { node.noted == ["suspend"] }
    }

    @Test func aFailedStartIsTriedOnceMoreThenSaid() async throws {
        try ranBefore()
        let node = FakeNode()
        let lifecycle = makeLifecycle([nil, nil, node])
        lifecycle.appeared()
        try await eventually { model.status == .failed }
        #expect(started.value == 2)
        // Opened again, it tries again.
        lifecycle.disappeared()
        lifecycle.appeared()
        try await eventually { model.status == .running }
    }

    @Test func aLockedStartWaitsForTheUnlock() async throws {
        try ranBefore()
        secrets.error = .locked
        let lifecycle = makeLifecycle([FakeNode()])
        lifecycle.appeared()
        try await eventually { model.status == .waitingForUnlock }
        #expect(started.value == 0)
        #expect(setAside.value == 0)
        secrets.error = nil
        lifecycle.unlocked()
        try await eventually { model.status == .running }
    }

    @Test func aRestoredIPhonePairsAgain() async throws {
        try ranBefore()
        secrets.forget()
        let node = FakeNode()
        let lifecycle = makeLifecycle([node])
        lifecycle.appeared()
        try await eventually { model.status == .needsPairingAgain }
        #expect(setAside.value == 1)
        #expect(started.value == 0)
        // iOS will ask about the network on this iPhone too: first the explanation.
        #expect(!lifecycle.mayStart)
        try await lifecycle.begin()
        #expect(model.node === node)
    }

    @Test func anAppThatCameWithoutItsFilesSaysSoToo() {
        model.defaults.set(true, forKey: NodeLifecycle.hadPCsKey)
        model.defaults.set(true, forKey: NodeLifecycle.connectedOnceKey)
        _ = makeLifecycle([])
        #expect(model.status == .needsPairingAgain)
        #expect(!model.defaults.bool(forKey: NodeLifecycle.connectedOnceKey))
    }

    @Test func stuckSocketsGetANewCoreButNotOverAndOver() async throws {
        try ranBefore()
        let first = FakeNode(), second = FakeNode()
        let lifecycle = makeLifecycle([first, second, FakeNode()])
        lifecycle.appeared()
        try await eventually { model.status == .running }
        model.apply([.networkStuck])
        try await eventually { model.node === second }
        #expect(first.noted == ["shutdown"])
        model.apply([.networkStuck])
        try await Task.sleep(for: .milliseconds(50))
        #expect(model.node === second)
    }

    @Test func anActionFromOutsideStartsItAndLetsItSleepAfter() async throws {
        try ranBefore()
        let node = FakeNode([pairedDevice("a", link: online())])
        let lifecycle = makeLifecycle([node])
        #expect(try await model.readyNode(pc: "a") === node)
        model.outsideEnded()
        try await eventually { node.noted == ["suspend"] }
        #expect(try await model.readyNode(pc: "a") === node)
        #expect(node.noted == ["suspend", "resume"])
        withExtendedLifetime(lifecycle) {}
    }

    @Test func anActionFromOutsideWithoutAPCSaysSo() async throws {
        let lifecycle = makeLifecycle([])
        await #expect(throws: AppModel.NotRunning(status: .idle)) { try await model.readyNode() }
        withExtendedLifetime(lifecycle) {}
    }
}
