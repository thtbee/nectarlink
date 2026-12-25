// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

func pairedDevice(_ id: String, name: String = "Studio PC", link: NectarlinkCore.Link = .offline(lastSeen: nil), pairedAt: Int64 = 1) -> PairedDevice {
    PairedDevice(
        id: id,
        info: DeviceInfo(name: name, kind: .desktop, os: "windows", osVersion: "11", model: nil, accent: nil),
        pairedAt: pairedAt,
        link: link,
        canWake: false,
        reconnect: true
    )
}

func online(_ rtt: UInt32 = 5) -> NectarlinkCore.Link {
    .online(relayed: false, rttMs: rtt)
}

@MainActor
func makeModel() -> AppModel {
    let suite = "test-\(UUID().uuidString)"
    return AppModel(defaults: UserDefaults(suiteName: suite) ?? .standard)
}

@MainActor
@Suite("AppModel")
struct AppModelTests {
    @Test func foldsAPCsEventsInOrder() {
        let model = makeModel()
        model.apply([
            .deviceAdded(device: pairedDevice("a")),
            .linkChanged(id: "a", link: .connecting),
            .linkChanged(id: "a", link: online(7)),
            .battery(id: "a", battery: Battery(level: 50, charging: false, plugged: nil)),
            .wakeInfoChanged(id: "a", canWake: true),
        ])
        #expect(model.pc?.connection == .connected(.init(relayed: false, roundTrip: 7)))
        #expect(model.pc?.battery?.level == 50)
        #expect(model.pc?.canWake == true)
    }

    @Test func eventsForAnUnknownPCChangeNothing() {
        let model = makeModel()
        model.apply([.linkChanged(id: "gone", link: online())])
        #expect(model.pcs.isEmpty)
    }

    @Test func whatPlaysIsForgottenWhenThePCLeaves() {
        let model = makeModel()
        let player = MediaPlayer(
            id: "p", app: "Music", title: nil, artist: nil, album: nil, playing: true, duration: nil,
            position: nil, actions: [], artKey: nil, art: nil
        )
        model.apply([.deviceAdded(device: pairedDevice("a", link: online())), .mediaChanged(id: "a", players: [player])])
        #expect(model.pc?.players.count == 1)
        model.apply([.linkChanged(id: "a", link: .offline(lastSeen: 100))])
        #expect(model.pc?.players.isEmpty == true)
        #expect(model.pc?.connection == .offline(lastSeen: Date(timeIntervalSince1970: 100)))
    }

    @Test func theChosenPCIsRememberedAndTheFirstOneIsUsedOtherwise() {
        let suite = "test-\(UUID().uuidString)"
        let model = AppModel(defaults: UserDefaults(suiteName: suite) ?? .standard)
        model.apply([.deviceAdded(device: pairedDevice("a")), .deviceAdded(device: pairedDevice("b"))])
        #expect(model.pc?.id == "a")
        model.select("b")
        model.select("not there")
        #expect(model.pc?.id == "b")
        let again = AppModel(defaults: UserDefaults(suiteName: suite) ?? .standard)
        again.apply([.deviceAdded(device: pairedDevice("a")), .deviceAdded(device: pairedDevice("b"))])
        #expect(again.pc?.id == "b")
        again.apply([.deviceRemoved(id: "b")])
        #expect(again.pc?.id == "a")
    }

    @Test func aTransferIsUpdatedInPlaceAndGoesWithItsPC() {
        let model = makeModel()
        model.apply([.deviceAdded(device: pairedDevice(PreviewModel.studio))])
        model.apply(PreviewModel.transfers.map { .transfer(transfer: $0) })
        #expect(model.transfers.count == 4)
        model.apply([.transfer(transfer: PreviewModel.transfer("1", .outgoing, ["Holiday.mov"], total: 10, done: 10, .done(saved: [])))])
        #expect(model.transfers.count == 4)
        #expect(model.transfers.first { $0.id == "1" }?.isOver == true)
        model.clearFinishedTransfers()
        #expect(model.transfers.map(\.id) == ["3"])
        model.apply([.deviceRemoved(id: PreviewModel.studio)])
        #expect(model.transfers.isEmpty)
    }

    @Test func countersGoUpWithTheirEvents() {
        let model = makeModel()
        model.apply([.queueChanged, .timelineChanged, .timelineChanged, .clipboardHistoryChanged])
        #expect(model.queueRevision == 1)
        #expect(model.timelineRevision == 2)
        #expect(model.clipboardRevision == 1)
    }

    @Test func aCallWithoutACoreSaysWhy() async {
        let model = makeModel()
        await #expect(throws: AppModel.NotRunning(status: .idle)) {
            try await model.attempt { $0.deviceId() }
        }
        model.setStatus(.waitingForUnlock)
        let id = await model.perform { $0.deviceId() }
        #expect(id == nil)
        #expect(model.lastError == Problem(AppModel.NotRunning(status: .waitingForUnlock).text))
    }

    @Test func aCallWaitsWhileTheCoreStarts() async throws {
        let model = makeModel()
        model.setStatus(.starting)
        let call = Task { try await model.attempt { $0.deviceId() } }
        await Task.yield()
        model.preview(PreviewNode(), pcs: [])
        #expect(try await call.value == "this-iphone")
    }

    @Test func aCancelledCallStopsWaiting() async {
        let model = makeModel()
        model.setStatus(.starting)
        let call = Task { await model.perform { $0.deviceId() } }
        await Task.yield()
        call.cancel()
        #expect(await call.value == nil)
    }

    @Test func detachingLeavesThePCsAsOffline() {
        let model = PreviewModel.make(.connected)
        model.detach(.idle)
        #expect(model.node == nil)
        #expect(model.pcs.count == 1)
        #expect(model.pc?.isConnected == false)
        #expect(model.pc?.players.isEmpty == true)
    }

    @Test func everyPreviewStateCanBeAskedForByName() {
        for state in PreviewModel.State.allCases {
            #expect(PreviewModel.requested(in: ["app", "-nl-ui-test", state.rawValue]) == state)
            _ = PreviewModel.make(state)
        }
        #expect(PreviewModel.requested(in: ["app", "-nl-ui-test"]) == nil)
        #expect(PreviewModel.requested(in: ["app"]) == nil)
    }
}

@Suite("EventBridge")
struct EventBridgeTests {
    @MainActor final class Seen {
        var batches: [[Event]] = []
        var events: [Event] { batches.flatMap { $0 } }
    }

    @Test func onlyTheNewestProgressOfATransferWaits() {
        var waiting: [Event] = []
        let running = { (done: UInt64) in
            Event.transfer(transfer: PreviewModel.transfer("t", .outgoing, ["a"], total: 10, done: done, .running))
        }
        let ended = Event.transfer(transfer: PreviewModel.transfer("t", .outgoing, ["a"], total: 10, done: 10, .done(saved: [])))
        EventBridge.add(running(1), to: &waiting)
        EventBridge.add(.queueChanged, to: &waiting)
        EventBridge.add(running(5), to: &waiting)
        #expect(waiting == [.queueChanged, running(5)])
        EventBridge.add(ended, to: &waiting)
        #expect(waiting == [.queueChanged, ended])
    }

    @Test func aThousandEventsArriveInOrder() async throws {
        let seen = await Seen()
        let bridge = EventBridge { seen.batches.append($0) }
        await Task.detached {
            for number in 0..<1000 { bridge.onEvent(event: .deviceRemoved(id: "\(number)")) }
        }.value
        try await eventually { seen.events.count == 1000 }
        #expect(await seen.events == (0..<1000).map { Event.deviceRemoved(id: "\($0)") })
    }

    @Test func heldEventsComeOnceReleased() async throws {
        let seen = await Seen()
        let bridge = EventBridge { seen.batches.append($0) }
        bridge.hold()
        bridge.onEvent(event: .queueChanged)
        bridge.onEvent(event: .timelineChanged)
        try await Task.sleep(for: .milliseconds(50))
        #expect(await seen.events.isEmpty)
        bridge.release()
        try await eventually { seen.events.count == 2 }
        #expect(await seen.events == [.queueChanged, .timelineChanged])
    }

    @Test func aFeatureCanListenToo() async {
        let bridge = EventBridge { _ in }
        let events = bridge.events()
        bridge.onEvent(event: .queueChanged)
        var iterator = events.makeAsyncIterator()
        #expect(await iterator.next() == .queueChanged)
    }
}

/// Waits up to five seconds for `condition`.
@MainActor
func eventually(_ condition: @MainActor () -> Bool, sourceLocation: SourceLocation = #_sourceLocation) async throws {
    let end = ContinuousClock.now + .seconds(5)
    while !condition() {
        guard ContinuousClock.now < end else {
            Issue.record("it never happened", sourceLocation: sourceLocation)
            return
        }
        try await Task.sleep(for: .milliseconds(5))
    }
}

/// A value the test and the code under test both reach.
final class Box<Value: Sendable>: Sendable {
    private let state: Mutex<Value>

    init(_ value: Value) { state = Mutex(value) }

    var value: Value {
        get { state.withLock { $0 } }
        set { state.withLock { $0 = newValue } }
    }
}
