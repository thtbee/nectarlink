// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Testing
@testable import NectarLink

/// The core's life when a PC's doorbell rings.
@MainActor
@Suite("Visits")
struct VisitLifecycleTests {
    let vault: KeyVault
    let model = makeModel()
    let node = FakeNode()
    let asleep = Box(0), awake = Box(0)

    init() throws {
        vault = KeyVault(store: MemorySecrets(), data: try temporaryFolder())
        _ = try vault.open()
        try Data("NLK1".utf8).write(to: vault.identity)
        node.found = .success(Visit(received: 2, files: 0, bytes: 0, names: [], ring: false, unlock: false))
    }

    private func makeLifecycle(fails: Bool = false) -> NodeLifecycle {
        let node = node, asleep = asleep, awake = awake
        nonisolated(unsafe) let given = node
        return NodeLifecycle(
            model: model, vault: vault,
            engine: .init(
                start: { _ in
                    awake.value += 1
                    return given
                },
                startAsleep: { _ in
                    asleep.value += 1
                    if fails { throw NectarlinkError.Internal(reason: "no core") }
                    return given
                },
                setKeyAside: {},
                pause: .milliseconds(1)
            ),
            defaults: model.defaults
        )
    }

    @Test func iOSStartsTheAppForIt() async throws {
        let lifecycle = makeLifecycle()
        let looks = Box([Bool]())
        lifecycle.onVisit = { looks.value.append($0) }
        let visit = try await lifecycle.visit("pc")
        #expect(visit.received == 2)
        #expect(asleep.value == 1 && awake.value == 0)
        #expect(node.noted == ["visit pc"])
        #expect(looks.value == [true, false])
        // Opened later, the same core wakes up.
        lifecycle.appeared()
        try await eventually { node.noted == ["visit pc", "resume"] }
        #expect(awake.value == 0)
    }

    @Test func aSleepingCoreVisitsAndGoesOnSleeping() async throws {
        let lifecycle = makeLifecycle()
        lifecycle.appeared()
        try await eventually { model.status == .running }
        await #expect(throws: NectarlinkError.Declined) { try await lifecycle.visit("pc") }
        lifecycle.disappeared()
        try await eventually { node.noted == ["suspend"] }
        async let first = lifecycle.visit("a")
        async let second = lifecycle.visit("b")
        _ = try await (first, second)
        #expect(node.noted.count == 3 && Set(node.noted.dropFirst()) == ["visit a", "visit b"])
    }

    @Test func openingTheAppEndsAVisit() async throws {
        let lifecycle = makeLifecycle()
        node.slowVisit = true
        let visit = Task { try await lifecycle.visit("pc") }
        try await eventually { node.noted == ["visit pc"] }
        lifecycle.appeared()
        await #expect(throws: NectarlinkError.Declined) { try await visit.value }
        try await eventually { node.noted.last == "resume" && model.status == .running }
    }

    @Test func aCoreThatDoesntStartAnswersToo() async throws {
        let lifecycle = makeLifecycle(fails: true)
        await #expect(throws: NectarlinkError.Declined) { try await lifecycle.visit("pc") }
        #expect(model.status == .failed)
    }
}
