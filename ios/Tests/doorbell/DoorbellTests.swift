// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// Bluetooth as a list of what was asked of it.
@MainActor
final class FakeRadio: DoorbellRadio {
    var heard: (@MainActor (DoorbellSignal) -> Void)?
    var calls: [String] = []
    var hellos: [Data] = []
    var chosen: Result<UUID, DoorbellTrouble> = .success(FakeRadio.studio)
    /// Whether the PC knows the hellos, and answers at all.
    var knows = true
    var connects = true
    /// Whether it rings for a hello as only the PC can, and for how many of them it doesn't.
    var isThePC = true
    var lost = 0

    static let studio = UUID(uuidString: "11111111-2222-3333-4444-555555555555") ?? UUID()

    func start() { calls.append("start") }

    func choose(pcName: String) async throws(DoorbellTrouble) -> UUID {
        calls.append("choose \(pcName)")
        return try chosen.get()
    }

    func connect(_ pc: UUID) {
        calls.append("connect")
        if connects { heard?(.ready(pc)) }
    }

    func say(_ hello: Data, to pc: UUID) async -> Bool {
        hellos.append(hello)
        // Before iOS says that the hello was taken.
        if lost > 0 {
            lost -= 1
        } else if isThePC, let ring = DoorbellRings.withKeyOfSevens[4] {
            heard?(.ring(pc, ring))
        }
        return knows
    }

    func forget(_ pc: UUID) { calls.append("forget") }
}

@MainActor
@Suite("Doorbell")
struct DoorbellTests {
    let radio = FakeRadio()
    let secrets = MemorySecrets()
    let file: URL
    static let key = Data(repeating: 7, count: 32)

    @MainActor
    final class Around {
        var visits: [String] = []
        var visit: Result<Visit, any Error> = .success(Visit(received: 0, files: 0, bytes: 0, names: [], ring: false, unlock: false))
        var told: [String] = []
        var ended: [String] = []
        var askForKey: Result<Data, any Error> = .success(DoorbellTests.key)
        var isOnScreen = false
        var clock: UInt64 = 1000
        var patience = Duration.seconds(30)
        var again = Duration.seconds(5)
        /// Off for a test that starts it itself.
        var starts = true
    }

    let around = Around()

    init() throws {
        file = try temporaryFolder().appending(path: "doorbell.json", directoryHint: .notDirectory)
    }

    private func makeDoorbell() -> Doorbell {
        let doorbell = Doorbell(records: DoorbellRecords(file: file, keys: secrets), radio: radio)
        let around = around
        var surroundings = Doorbell.Surroundings(
            askForKey: { _ in try around.askForKey.get() },
            end: { around.ended.append($0) },
            visit: { pc in
                around.visits.append(pc)
                return try around.visit.get()
            },
            notify: { id, name, text in around.told.append("\(id)|\(name)|\(text)") },
            isOnScreen: { around.isOnScreen },
            now: { MainActor.assumeIsolated { around.clock } }
        )
        surroundings.answers = around.patience
        surroundings.again = around.again
        doorbell.surroundings = surroundings
        // Last, as in the app: a PC in reach is said hello to at once.
        if around.starts { doorbell.activate() }
        return doorbell
    }

    private func ring(_ counter: UInt64) throws -> Data {
        try #require(DoorbellRings.withKeyOfSevens[counter])
    }

    private func setUpDoorbell() async throws -> Doorbell {
        let doorbell = makeDoorbell()
        try await doorbell.setUp("pc", name: "Studio PC")
        return doorbell
    }

    @Test func setUpKeepsTheKeyAndSaysHello() async throws {
        let doorbell = try await setUpDoorbell()
        #expect(doorbell.state("pc") == .on)
        #expect(radio.calls == ["start", "choose Studio PC", "connect"])
        #expect(radio.hellos.count == 1 && radio.hellos.first == doorbellHello(key: Self.key, counter: 1000))
        #expect(around.visits.isEmpty, "that ring only said which PC it is")
        #expect(secrets.names == ["pc"])
        // The key is in the keychain only.
        let kept = try String(contentsOf: file, encoding: .utf8)
        #expect(!kept.contains(Self.key.base64EncodedString()) && kept.contains("Studio PC"))
    }

    @Test(arguments: [DoorbellTrouble.cancelled, .notFound])
    func whatIOSCouldntDoLeavesNothing(_ trouble: DoorbellTrouble) async throws {
        radio.chosen = .failure(trouble)
        let doorbell = makeDoorbell()
        await #expect(throws: trouble) { try await doorbell.setUp("pc", name: "Studio PC") }
        #expect(doorbell.state("pc") == .off && secrets.names.isEmpty)
        #expect(!radio.calls.contains("connect"))
        #expect(around.ended == ["pc"], "the PC needn't be found any more")
    }

    @Test func aPCThatDoesntKnowTheKeyIsForgotten() async throws {
        radio.knows = false
        let doorbell = makeDoorbell()
        await #expect(throws: DoorbellTrouble.notFound) { try await doorbell.setUp("pc", name: "Studio PC") }
        #expect(doorbell.state("pc") == .off && secrets.names.isEmpty)
        #expect(radio.calls.last == "forget")
    }

    @Test func aPCThatNeverConnectsIsGivenUp() async throws {
        radio.connects = false
        around.patience = .milliseconds(20)
        let doorbell = makeDoorbell()
        await #expect(throws: DoorbellTrouble.notFound) { try await doorbell.setUp("pc", name: "Studio PC") }
        #expect(secrets.names.isEmpty)
    }

    /// Any device can have the same service and take a hello.
    @Test func aDeviceThatOnlyTakesTheHelloIsntThePC() async throws {
        radio.isThePC = false
        around.again = .milliseconds(10)
        let doorbell = makeDoorbell()
        await #expect(throws: DoorbellTrouble.notFound) { try await doorbell.setUp("pc", name: "Studio PC") }
        #expect(doorbell.state("pc") == .off && secrets.names.isEmpty)
        #expect(radio.hellos.count == 3 && Set(radio.hellos).count == 3)
        #expect(around.ended == ["pc"])
        #expect(radio.calls.last == "forget")
    }

    @Test func aRingThatWasLostIsAskedForAgain() async throws {
        radio.lost = 1
        around.again = .milliseconds(10)
        let doorbell = try await setUpDoorbell()
        #expect(doorbell.state("pc") == .on && radio.hellos.count == 2)
    }

    @Test func aPCThatSaysNo() async throws {
        let doorbell = makeDoorbell()
        around.askForKey = .failure(NectarlinkError.Denied)
        await #expect(throws: DoorbellTrouble.bluetoothOff) { try await doorbell.setUp("pc", name: "Studio PC") }
        around.askForKey = .failure(NectarlinkError.Unsupported)
        await #expect(throws: DoorbellTrouble.refused) { try await doorbell.setUp("pc", name: "Studio PC") }
        #expect(radio.calls.isEmpty, "Bluetooth isn't touched before the PC agrees")
        #expect(around.ended.isEmpty)
    }

    @Test func aKeychainThatCantKeepIt() async throws {
        secrets.error = .failed(-1)
        let doorbell = makeDoorbell()
        await #expect(throws: DoorbellTrouble.notKept) { try await doorbell.setUp("pc", name: "Studio PC") }
        #expect(radio.calls.last == "forget")
    }

    /// iOS starts the app for a ring: everything is there again, and hellos go on counting.
    @Test func afterARestartItConnectsAgain() async throws {
        _ = try await setUpDoorbell()
        radio.calls = []
        around.clock = 5
        let doorbell = makeDoorbell()
        #expect(doorbell.state("pc") == .on)
        #expect(radio.calls == ["start", "connect"])
        // The clock was set back: one more than the last, never the same.
        try await eventually { radio.hellos.count == 2 }
        #expect(radio.hellos.last == doorbellHello(key: Self.key, counter: 1001))
    }

    @Test func withoutADoorbellBluetoothStaysOff() {
        _ = makeDoorbell()
        #expect(radio.calls.isEmpty)
    }

    /// Before the first unlock after a restart the list is there and can't be read.
    @Test func aListThatCantBeReadIsReadLater() async throws {
        _ = try await setUpDoorbell()
        let kept = try Data(contentsOf: file)
        // A folder of that name can't be read as a file, by anybody.
        try FileManager.default.removeItem(at: file)
        try FileManager.default.createDirectory(at: file, withIntermediateDirectories: false)
        radio.calls = []
        around.starts = false
        let doorbell = makeDoorbell()
        doorbell.activate()
        doorbell.appeared()
        await #expect(throws: DoorbellTrouble.notKept) { try await doorbell.setUp("pc", name: "Studio PC") }
        #expect(radio.calls.isEmpty && around.ended.isEmpty)
        #expect(secrets.names == ["pc"], "its key is still good")

        try FileManager.default.removeItem(at: file)
        try kept.write(to: file)
        doorbell.activate()
        #expect(doorbell.state("pc") == .on)
        #expect(radio.calls == ["start", "connect"])
        // Said again, it does nothing twice.
        doorbell.appeared()
        #expect(radio.calls == ["start", "connect"])
    }

    /// The key went when it ended, but the list couldn't be written.
    @Test func whatHasNoKeyLeftIsTakenOut() async throws {
        _ = try await setUpDoorbell()
        try secrets.remove("pc")
        radio.calls = []
        #expect(makeDoorbell().state("pc") == .off)
        #expect(radio.calls.isEmpty && DoorbellRecords(file: file, keys: secrets).all.isEmpty)
        // One that can't be read now isn't gone.
        _ = try await setUpDoorbell()
        secrets.error = .locked
        #expect(makeDoorbell().state("pc") == .on)
    }

    @Test func aRingVisitsItsPCOnce() async throws {
        let doorbell = try await setUpDoorbell()
        defer { withExtendedLifetime(doorbell) {} }
        radio.heard?(.ring(FakeRadio.studio, try ring(5)))
        try await eventually { around.visits == ["pc"] }
        // Again the same, an older one, noise, and one from a PC that isn't known.
        radio.heard?(.ring(FakeRadio.studio, try ring(5)))
        radio.heard?(.ring(FakeRadio.studio, try ring(4)))
        radio.heard?(.ring(FakeRadio.studio, Data(repeating: 1, count: 16)))
        radio.heard?(.ring(UUID(), try ring(6)))
        try await Task.sleep(for: .milliseconds(30))
        #expect(around.visits == ["pc"])
        radio.heard?(.ring(FakeRadio.studio, try ring(6)))
        try await eventually { around.visits == ["pc", "pc"] }

        // Not after a restart of the app either.
        let again = makeDoorbell()
        radio.heard?(.ring(FakeRadio.studio, try ring(6)))
        try await Task.sleep(for: .milliseconds(30))
        #expect(around.visits.count == 2)
        #expect(again.state("pc") == .on)
    }

    @Test func aLockedKeychainTakesNoRing() async throws {
        let doorbell = try await setUpDoorbell()
        defer { withExtendedLifetime(doorbell) {} }
        secrets.error = .locked
        radio.heard?(.ring(FakeRadio.studio, try ring(5)))
        try await Task.sleep(for: .milliseconds(30))
        #expect(around.visits.isEmpty)
        secrets.error = nil
        radio.heard?(.ring(FakeRadio.studio, try ring(5)))
        try await eventually { around.visits == ["pc"] }
    }

    @Test func bigFilesAreToldOnceUntilTheAppWasOpen() async throws {
        let doorbell = try await setUpDoorbell()
        around.visit = .success(Visit(received: 1, files: 1, bytes: 2_400_000_000, names: ["film.mp4"], ring: false, unlock: false))
        await doorbell.visit("pc")
        await doorbell.visit("pc")
        #expect(around.told.count == 1)
        let told = try #require(around.told.first)
        #expect(told.hasPrefix("doorbell:waiting:pc|Studio PC|") && told.contains("film.mp4"))
        // Something else waits now.
        around.visit = .success(Visit(received: 0, files: 3, bytes: 2_500_000_000, names: ["film.mp4", "b", "c"], ring: false, unlock: false))
        await doorbell.visit("pc")
        #expect(around.told.count == 2)
        doorbell.appeared()
        await doorbell.visit("pc")
        #expect(around.told.count == 3)
    }

    @Test func whatThePCsUserWantsIsToldEachTime() async throws {
        let doorbell = try await setUpDoorbell()
        around.visit = .success(Visit(received: 0, files: 0, bytes: 0, names: [], ring: true, unlock: true))
        await doorbell.visit("pc")
        await doorbell.visit("pc")
        #expect(around.told.map { $0.split(separator: "|")[0] } == ["doorbell:ring:pc", "unlock:pc", "doorbell:ring:pc", "unlock:pc"])
    }

    @Test func aPCThatCantBeReachedIsToldOnce() async throws {
        let doorbell = try await setUpDoorbell()
        around.visit = .failure(NectarlinkError.Offline)
        await doorbell.visit("pc")
        await doorbell.visit("pc")
        #expect(around.told.count == 1)
        // With the app open the session does it, and nothing has to be said.
        around.visit = .failure(NectarlinkError.Declined)
        doorbell.appeared()
        await doorbell.visit("pc")
        #expect(around.told.count == 1)
        around.isOnScreen = true
        around.visit = .failure(NectarlinkError.Offline)
        await doorbell.visit("pc")
        #expect(around.told.count == 1)
    }

    @Test func itEndsFromBothSidesAndInSettings() async throws {
        let doorbell = try await setUpDoorbell()
        await doorbell.turnOff("pc")
        #expect(doorbell.state("pc") == .off && secrets.names.isEmpty)
        #expect(around.ended == ["pc"] && radio.calls.last == "forget")

        try await doorbell.setUp("pc", name: "Studio PC")
        doorbell.ended("pc")
        #expect(doorbell.state("pc") == .off && secrets.names.isEmpty)
        #expect(around.ended == ["pc"], "the PC knows")

        try await doorbell.setUp("pc", name: "Studio PC")
        radio.heard?(.takenAway(FakeRadio.studio))
        try await eventually { doorbell.state("pc") == .off }
        #expect(around.ended == ["pc", "pc"])
        #expect(DoorbellRecords(file: file, keys: secrets).all.isEmpty)
    }

    @Test func eachTroubleHasWordsButClosingTheList() {
        #expect(DoorbellTrouble.cancelled.text("Studio PC") == nil)
        for trouble in [DoorbellTrouble.bluetoothOff, .notFound, .refused, .notKept] {
            #expect(trouble.text("Studio PC") != nil)
        }
    }
}
