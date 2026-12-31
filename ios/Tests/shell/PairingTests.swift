// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// A core whose pairing the test plays.
final class PairingNode: NectarlinkNode, @unchecked Sendable {
    let calls = Mutex<[String]>([])
    nonisolated(unsafe) var failure: NectarlinkError?
    nonisolated(unsafe) var unreached: PairingUnreached?
    nonisolated(unsafe) var answerFails = false

    convenience init() { self.init(noHandle: .init()) }

    var noted: [String] { calls.withLock { $0 } }
    private func note(_ call: String) throws {
        calls.withLock { $0.append(call) }
        if let failure { throw failure }
    }

    override func peerOffers(id: String, capability: String) throws -> Bool { false }
    override func replacedDevices() throws -> [ReplacedDevice] { [] }
    override func pairingStartQr() async throws -> String {
        try note("accept")
        return ""
    }
    override func setDiscoveryFast(fast: Bool) { calls.withLock { $0.append("fast \(fast)") } }
    override func discoveredDevices() -> [DiscoveredDevice] {
        [DiscoveredDevice(id: "pc", name: "Studio PC"), DiscoveredDevice(id: "quiet", name: nil)]
    }
    override func pairingJoin(link: String) async throws { try note("join") }
    override func pairingJoinCompared(link: String) async throws { try note("compare") }
    override func pairingStartNearby(peer: String) async throws { try note("nearby \(peer)") }
    override func pairingUnreached() -> PairingUnreached? { unreached }
    override func pairingCancel() { calls.withLock { $0.append("cancel") } }
    override func pairingAnswer(peer: String, code: String, codesMatch: Bool) throws {
        calls.withLock { $0.append("answer \(code) \(codesMatch)") }
        if answerFails { throw NectarlinkError.NotPairing }
    }
}

@MainActor
@Suite("Pairing")
struct PairingTests {
    let model = makeModel()
    let node = PairingNode()
    let flow: PairingFlow
    static let code = "nectarlink://pair?v=0&id=pc&s=c2VjcmV0&n=Studio%20PC"

    init() {
        let model = model
        model.preview(node, pcs: [])
        flow = PairingFlow(model: model, mayStart: { true }, start: {})
        let flow = flow
        model.observe { flow.note($0) }
    }

    private var info: DeviceInfo { pairedDevice("pc").info }

    private func text(_ failure: PairingFailure, _ why: PairingUnreached? = nil, _ network: AppModel.LocalNetwork = .ok) -> String {
        PairingTrouble.from(failure, unreached: why, network: network).text
    }

    @Test func aScannedCodePairs() async throws {
        await flow.open()
        #expect(flow.nearby.map(\.id) == ["pc"])
        flow.scanned(Self.code)
        #expect(flow.step == .connecting(name: "Studio PC"))
        try await eventually { node.noted.contains("join") }
        model.apply([.deviceAdded(device: pairedDevice("pc")), .paired(device: pairedDevice("pc"))])
        #expect(flow.step == .paired(id: "pc", name: "Studio PC"))
        #expect(model.pc?.id == "pc")
        flow.close()
        #expect(flow.step == .looking)
        try await eventually { node.noted.suffix(2) == ["fast false", "cancel"] }
    }

    @Test func aPCMayStartItWhileTheScreenIsOpen() async throws {
        await flow.open()
        try await eventually { node.noted == ["fast true", "accept"] }
        // Five minutes on, it goes on by itself.
        model.apply([.pairingFailed(failure: .expired)])
        try await eventually { node.noted.filter { $0 == "accept" }.count == 2 }
        #expect(flow.step == .looking)

        let comparison = PairingFlow.Comparison(peer: "pc", code: "012345", name: "Studio PC", system: "Windows")
        model.apply([.pairingCode(peer: "pc", code: "012345", device: info, asked: true)])
        #expect(flow.ask == comparison)
        #expect(flow.step == .looking)
        flow.compareAsk()
        #expect(flow.ask == nil)
        #expect(flow.step == .comparing(comparison))
        flow.answer(true)
        model.apply([.paired(device: pairedDevice("pc"))])
        #expect(flow.step == .paired(id: "pc", name: "Studio PC"))
    }

    @Test func aPCThatAsksCanBeIgnoredOrThinkBetterOfIt() async throws {
        await flow.open()
        let asks = Event.pairingCode(peer: "pc", code: "012345", device: info, asked: true)
        model.apply([asks])
        flow.ignoreAsk()
        #expect(flow.ask == nil)
        try await eventually { node.noted.contains("answer 012345 false") }
        model.apply([asks, .pairingFailed(failure: .cancelled)])
        #expect(flow.ask == nil)
        #expect(flow.step == .looking)
    }

    @Test func aNewTryNeverMeetsTheEndOfTheLast() async throws {
        await flow.open()
        flow.scanned(Self.code)
        try await eventually { node.noted.contains("join") }
        flow.reset()
        flow.scanned(Self.code)
        try await eventually { node.noted.filter { $0 == "join" }.count == 2 }
        #expect(node.noted.last == "join")
        #expect(node.noted.dropLast().suffix(2) == ["cancel", "accept"])
    }

    @Test func anotherCodeIsOnlyMentioned() {
        flow.scanned("https://example.com")
        #expect(flow.step == .looking)
        #expect(flow.scannedSomethingElse)
    }

    @Test func aNearbyPCComparesSixDigits() async throws {
        await flow.open()
        flow.pick(flow.nearby[0])
        try await eventually { node.noted.contains("nearby pc") }
        model.apply([.pairingCode(peer: "pc", code: "012345", device: info, asked: false)])
        let comparison = PairingFlow.Comparison(peer: "pc", code: "012345", name: "Studio PC", system: "Windows")
        #expect(flow.step == .comparing(comparison))
        flow.answer(true)
        #expect(flow.step == .confirming(comparison))
        try await eventually { node.noted.contains("answer 012345 true") }
        model.apply([.paired(device: pairedDevice("pc"))])
        #expect(flow.step == .paired(id: "pc", name: "Studio PC"))
    }

    @Test func aLinkFromOutsideAlwaysCompares() async throws {
        let link = try #require(PairingLink(Self.code))
        flow.join(link)
        try await eventually { node.noted == ["compare"] }
    }

    @Test func codesThatDifferPairNothing() async throws {
        flow.pick(DiscoveredDevice(id: "pc", name: "Studio PC"))
        model.apply([.pairingCode(peer: "pc", code: "012345", device: info, asked: false)])
        flow.answer(false)
        #expect(flow.step == .failed(.codesDiffered))
        try await eventually { node.noted.contains("answer 012345 false") }
        // The core reports it too: the words stay the user's own reason.
        model.apply([.pairingFailed(failure: .declined)])
        #expect(flow.step == .failed(.codesDiffered))
    }

    @Test func anAnswerThatNeverArrivesDoesNotWaitForGood() async throws {
        node.answerFails = true
        flow.pick(DiscoveredDevice(id: "pc", name: "Studio PC"))
        model.apply([.pairingCode(peer: "pc", code: "012345", device: info, asked: false)])
        flow.answer(true)
        try await eventually { if case .failed = flow.step { true } else { false } }
    }

    @Test func cancellingTellsTheCoreAndDropsLateAnswers() async throws {
        node.failure = .Timeout
        flow.scanned(Self.code)
        flow.reset()
        #expect(flow.step == .looking)
        try await eventually { node.noted.contains("cancel") }
        try await Task.sleep(for: .milliseconds(50))
        #expect(flow.step == .looking)
    }

    @Test func aFailedCallSaysWhatTheCoreFound() async throws {
        node.failure = .Timeout
        node.unreached = .shutOut
        flow.scanned(Self.code)
        try await eventually { flow.step == .failed(.from(.unreachable, unreached: .shutOut, network: .ok)) }
        node.failure = nil
        flow.tryAgain()
        try await eventually { node.noted == ["join", "join"] }
        #expect(flow.step == .connecting(name: "Studio PC"))
    }

    @Test func eventsWithoutAPairingChangeNothing() {
        model.apply([
            .pairingFailed(failure: .expired),
            .pairingCode(peer: "x", code: "111111", device: info, asked: true),
            .paired(device: pairedDevice("x")),
        ])
        #expect(flow.step == .looking)
    }

    @Test func nearbyPCsComeAndGo() {
        model.apply([.discovered(device: DiscoveredDevice(id: "a", name: "A")), .discovered(device: DiscoveredDevice(id: "b", name: "B"))])
        model.apply([.discovered(device: DiscoveredDevice(id: "a", name: nil))])
        #expect(flow.nearby.map(\.id) == ["b"])
        model.apply([.discoveryExpired(id: "b")])
        #expect(flow.nearby.isEmpty)
    }

    /// Every row of the error table has words of its own.
    @Test func everyErrorHasItsOwnWords() {
        let texts = [
            text(.unreachable, .noNetwork), text(.unreachable, .otherNetwork), text(.unreachable, .shutOut),
            text(.unreachable, .noAnswer), text(.unreachable, .noAnswer, .refused), text(.tooOld), text(.expired),
            PairingTrouble.codesDiffered.text, text(.rejected), text(.declined), text(.cancelled), text(.notPairing),
            text(.other(message: "x")), PairingTrouble.notOurCode.text,
        ]
        #expect(Set(texts).count == texts.count)
        #expect(texts.allSatisfy { !$0.isEmpty })
    }

    @Test func aRefusedNetworkComesBeforeEveryOtherGuess() {
        #expect(PairingTrouble.from(.unreachable, unreached: .otherNetwork, network: .refused).fixes.first == .settings)
        #expect(text(.unreachable, nil, .noWifi) == text(.unreachable, .noNetwork))
    }
}

@Suite("LinkInbox")
struct LinkInboxTests {
    let inbox: LinkInbox
    let now = Date(timeIntervalSince1970: 1_800_000_000)

    init() throws {
        inbox = LinkInbox(defaults: try #require(UserDefaults(suiteName: "test-\(UUID().uuidString)")))
    }

    private func link(_ secret: String = "a") throws -> PairingLink {
        try #require(PairingLink("nectarlink://pair?v=0&id=pc&s=\(secret)"))
    }

    @Test func aNewLinkAsks() throws {
        #expect(inbox.take(try link(), atStart: true, now: now))
        #expect(inbox.take(try link("b"), atStart: true, now: now))
    }

    @Test func theSameLinkHoursLaterAtTheStartIsAnOldOne() throws {
        #expect(inbox.take(try link(), atStart: true, now: now))
        #expect(!inbox.take(try link(), atStart: true, now: now + 3600))
        // And stays one, however often iOS hands it over.
        #expect(!inbox.take(try link(), atStart: true, now: now + 3601))
    }

    @Test func openedAnewWhileTheAppRunsItAsksAgain() throws {
        #expect(inbox.take(try link(), atStart: false, now: now))
        #expect(inbox.take(try link(), atStart: false, now: now + 3600))
    }

    @Test func scannedAgainWhileTheCodeIsGoodItAsks() throws {
        #expect(inbox.take(try link(), atStart: true, now: now))
        #expect(inbox.take(try link(), atStart: true, now: now + 60))
    }

    @Test func aLinkThatPairedIsUsedUp() throws {
        #expect(inbox.take(try link(), atStart: true, now: now))
        inbox.finish(try link())
        #expect(!inbox.take(try link(), atStart: true, now: now + 10))
    }

    @Test func keepsNoSecretAndNotForGood() throws {
        for number in 0..<30 { _ = inbox.take(try link("secret\(number)"), atStart: true, now: now + Double(number)) }
        let kept = try #require(inbox.defaults.dictionary(forKey: LinkInbox.key))
        #expect(kept.count == 8)
        #expect(!String(describing: kept).contains("secret"))
    }
}
