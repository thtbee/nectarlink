// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import Testing

@testable import NectarLink

@MainActor
@Suite("Deck")
struct DeckTests {
    private func tile(_ kind: String, label: String = "x", needsCommands: Bool = false) -> DeckTile {
        DeckTile(id: "t", label: label, icon: "lock", color: "amber", kind: kind, image: nil, needsCommands: needsCommands)
    }

    private var state: DeckState { PreviewModel.pc().deckState! }

    @Test("tiles light up with what they switch")
    func live() {
        var state = state
        #expect(tile("media_play_pause").isOn(state))
        #expect(tile("media_play_pause").shownIcon(state) == .pause)
        #expect(tile("volume_mute").liveText(state)?.contains("40") == true)
        #expect(!tile("toggle").isOn(state))
        state.togglesOn = ["t"]
        state.muted = true
        #expect(tile("toggle").isOn(state) && tile("volume_mute").isOn(state))
        #expect(!tile("lock_pc").isOn(state) && tile("lock_pc").liveText(state) == nil)
        #expect(!tile("toggle").isOn(nil))
    }

    @Test("shutting down and restarting ask first, commands are known by kind or mark")
    func kinds() {
        #expect(tile("shut_down_pc").power == .shutDown && tile("restart_pc").power == .restart && tile("lock_pc").power == nil)
        #expect(tile("run_command").runsCommands && tile("macro", needsCommands: true).runsCommands && !tile("macro").runsCommands)
        #expect(tile("x", label: "My own").shownLabel == "My own")
    }

    @Test("a refused command locks the command tiles until one runs")
    func commands() async {
        let deck = DeckModel()
        let command = tile("run_command")
        await deck.press(command) { _ in throw NectarlinkError.Denied } access: { .allowed }
        #expect(deck.commandsAreOff)
        #expect(deck.state(of: command, live: nil, isConnected: true) == .locked)
        #expect(deck.state(of: tile("lock_pc"), live: nil, isConnected: true) == .normal)
        await deck.press(command) { _ in } access: { .allowed }
        #expect(!deck.commandsAreOff)
    }

    @Test("refused altogether isn't about the commands")
    func denied() async {
        let deck = DeckModel()
        await deck.press(tile("run_command")) { _ in throw NectarlinkError.Denied } access: { .denied }
        #expect(!deck.commandsAreOff)
    }

    @Test("a tile says it's on its way, and that it failed, for a while")
    func failing() async throws {
        let deck = DeckModel(failureShows: .milliseconds(50))
        let lock = tile("lock_pc")
        await deck.press(lock) { _ in
            #expect(deck.state(of: lock, live: nil, isConnected: true) == .loading)
            throw NectarlinkError.Timeout
        } access: { .allowed }
        #expect(deck.state(of: lock, live: nil, isConnected: true) == .failed)
        #expect(deck.state(of: lock, live: nil, isConnected: false) == .unavailable)
        for _ in 0..<100 where !deck.failed.isEmpty { try await Task.sleep(for: .milliseconds(20)) }
        #expect(deck.failed.isEmpty)
    }
}

@MainActor
@Suite("PC switches")
struct PCSwitchesTests {
    @Test("the screen shows what was asked for until the PC says so")
    func pending() {
        var state = PreviewModel.pc().deckState!
        state.outputDevices = [AudioOutputDevice(id: "a", name: "A", isDefault: true), AudioOutputDevice(id: "b", name: "B", isDefault: false)]
        var pending = PendingSwitches(volume: 70, muted: true, output: "b", wifi: false)
        let shown = pending.applied(to: state)
        #expect(shown.volume == 70 && shown.muted && shown.wifi == false && shown.bluetooth == state.bluetooth)
        #expect(shown.outputDevices.first(where: \.isDefault)?.id == "b")
        pending.settle(with: state)
        #expect(pending.volume == 70)
        pending.settle(with: shown)
        #expect(pending.isEmpty)
    }

    @Test("a radio the PC doesn't have isn't made up")
    func noRadio() {
        var state = PreviewModel.pc().deckState!
        state.wifi = nil
        #expect(PendingSwitches(wifi: true).applied(to: state).wifi == nil)
    }

    @MainActor
    private final class SlowPC {
        var sent: [UInt8?] = []
        var release: CheckedContinuation<Void, Never>?

        func take(_ change: PendingSwitches) async -> Bool {
            sent.append(change.volume)
            if sent.count == 1 { await withCheckedContinuation { release = $0 } }
            return true
        }
    }

    @Test("of the volumes a finger passes only the newest goes after the first")
    func coalesces() async throws {
        let pc = SlowPC()
        let switches = PCSwitches { await pc.take($0) }
        for volume in 1...9 { switches.set(PendingSwitches(volume: UInt8(volume) * 10)) }
        for _ in 0..<100 where pc.release == nil { try await Task.sleep(for: .milliseconds(10)) }
        for volume in 1...5 { switches.set(PendingSwitches(volume: UInt8(volume))) }
        try #require(pc.release).resume()
        for _ in 0..<100 where pc.sent.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(pc.sent == [90, 5])
        #expect(switches.shown(PreviewModel.pc().deckState!).volume == 5)
    }

    @Test("what the PC refused goes back on the screen")
    func refused() async throws {
        let switches = PCSwitches { _ in false }
        let state = PreviewModel.pc().deckState!
        switches.set(PendingSwitches(muted: true))
        #expect(switches.shown(state).muted)
        for _ in 0..<100 where switches.shown(state).muted { try await Task.sleep(for: .milliseconds(10)) }
        #expect(!switches.shown(state).muted)
    }
}

@MainActor
@Suite("PC outputs")
struct PcOutputsTests {
    private let levels = PreviewScreens.severalOutputs
    private var state: DeckState { PreviewScreens.deckState(with: levels) }

    @Test("by name, and none moves when another becomes the default")
    func order() {
        #expect(ListedOutput.all(state, levels: levels).map(\.id) == ["headphones", "display", "speakers"])
        let switched = PendingSwitches(output: "headphones").applied(to: state)
        let listed = ListedOutput.all(switched, levels: levels)
        #expect(listed.map(\.id) == ["headphones", "display", "speakers"])
        // The tap shows before the PC's list says so.
        #expect(listed.filter(\.isDefault).map(\.id) == ["headphones"])
        #expect(listed[0].volume == 65 && listed[0].muted == true && listed[1].volume == nil && listed[1].muted == nil)
    }

    @Test("without the PC's list its outputs are there, without volumes and without this iPhone")
    func older() {
        var state = state
        state.outputDevices.append(AudioOutputDevice(id: "nectarlink:phone_speaker", name: "A", isDefault: false))
        for levels in [nil, []] as [[PcOutput]?] {
            let listed = ListedOutput.all(state, levels: levels)
            #expect(listed.map(\.id) == ["headphones", "display", "speakers"])
            #expect(listed.allSatisfy { $0.volume == nil && $0.muted == nil })
            #expect(listed.filter(\.isDefault).map(\.id) == ["speakers"])
        }
    }

    @Test("a volume shows on its own output until the PC says so, and never where it can't be set")
    func pending() {
        var pending = PendingSwitches(levels: ["speakers": OutputLevel(volume: 70), "display": OutputLevel(volume: 5, muted: true)])
            .merged(with: PendingSwitches(levels: ["speakers": OutputLevel(muted: true)]))
        #expect(pending.levels["speakers"] == OutputLevel(volume: 70, muted: true))
        let shown = pending.applied(to: levels)
        #expect(shown[2].volume == 70 && shown[2].muted == true && shown[1] == levels[1] && shown[0] == levels[0])
        #expect(pending.applied(to: state) == state)
        pending.settle(with: levels)
        #expect(pending.levels["speakers"] == OutputLevel(volume: 70, muted: true))
        pending.settle(with: shown)
        #expect(pending.levels["speakers"] == nil)
    }

    @Test("the PC is asked for one thing after the other")
    func parts() {
        let all = PendingSwitches(volume: 1, output: "b", levels: ["b": OutputLevel(volume: 2), "a": OutputLevel(muted: true)])
        #expect(all.parts == [
            PendingSwitches(volume: 1), PendingSwitches(output: "b"),
            PendingSwitches(levels: ["a": OutputLevel(muted: true)]), PendingSwitches(levels: ["b": OutputLevel(volume: 2)]),
        ])
        #expect(PendingSwitches().parts.isEmpty)
    }

    @MainActor
    private final class Said {
        var failures: [String] = []
    }

    @Test("a switch the PC can't do says so and puts the tick back")
    func refused() async throws {
        let model = PreviewModel.make()
        let node = try #require(model.node as? PreviewNode)
        node.screens.withLock { $0.errors["output"] = .Internal(reason: "no") }
        let said = Said()
        let switches = PCSwitches(model: model, pc: PreviewModel.studio) { error, change in
            said.failures.append("\(change.output ?? ""): \(PcOutputsSheet.text(for: error, switching: true, pc: "Studio PC"))")
        }
        switches.set(PendingSwitches(output: "headphones"))
        #expect(switches.shown(state).outputDevices.first(where: \.isDefault)?.id == "headphones")
        for _ in 0..<200 where said.failures.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(said.failures == ["headphones: Studio PC couldn't switch to that output."])
        for _ in 0..<200 where switches.shown(state) != state { try await Task.sleep(for: .milliseconds(10)) }
        #expect(switches.shown(state) == state)
        // It's said on the list, not once more over the app.
        #expect(model.lastError == nil)
    }

    @Test("each reason is said as it is")
    func reasons() {
        let denied = PcOutputsSheet.text(for: NectarlinkError.Denied, switching: true, pc: "Studio PC")
        #expect(denied == Problem.describe(NectarlinkError.Denied, pc: "Studio PC"))
        let gone = PcOutputsSheet.text(for: NectarlinkError.NotFound, switching: false, pc: "Studio PC")
        #expect(gone == Problem.describe(NectarlinkError.NotFound, pc: "Studio PC"))
    }

    @Test("the PC is asked in turn, and its volumes go when nobody looks or it's gone")
    func follows() async throws {
        let model = PreviewModel.make()
        let node = try #require(model.node as? PreviewNode)
        node.screens.withLock { $0.outputs = PreviewScreens.severalOutputs }
        let asked = { node.screens.withLock { $0.calls.filter { $0.hasPrefix("outputs.") } } }
        // Closed and opened again at once.
        for on in [true, false, true] { model.followOutputs(of: PreviewModel.studio, on) }
        for _ in 0..<200 where asked().count < 3 || model.pc(PreviewModel.studio)?.outputs == nil { try await Task.sleep(for: .milliseconds(10)) }
        #expect(asked() == ["outputs.on", "outputs.off", "outputs.on"])
        #expect(model.pc(PreviewModel.studio)?.outputs == PreviewScreens.severalOutputs)
        model.apply([.linkChanged(id: PreviewModel.studio, link: .offline(lastSeen: 1))])
        #expect(model.pc(PreviewModel.studio)?.outputs == nil)
    }
}

@MainActor
@Suite("Playing")
struct NowPlayingTests {
    private var player: MediaPlayer { PreviewModel.pc().players[0] }

    @Test("the track goes on by itself while it plays, and stops at its end")
    func position() throws {
        let start = Date(timeIntervalSince1970: 100)
        var player = player
        var track = try #require(TrackPosition(player, saidAt: start))
        #expect(track.at(start) == 61)
        #expect(track.at(start.addingTimeInterval(10)) == 71)
        #expect(track.at(start.addingTimeInterval(10_000)) == 214)
        #expect(track.at(start.addingTimeInterval(-50)) == 61)
        player.playing = false
        track = try #require(TrackPosition(player, saidAt: start))
        #expect(track.at(start.addingTimeInterval(10)) == 61)
        player.duration = nil
        #expect(TrackPosition(player, saidAt: start) == nil)
    }

    @Test("two windows of one player keep a card each, the playing one first")
    func unique() {
        var paused = player
        paused.playing = false
        let cards = PlayerCards.unique([paused, player, paused])
        #expect(cards.map(\.id) == ["player#2", "player", "player#3"])
    }
}

@Suite("Connection Doctor")
struct DoctorTests {
    private func facts(_ network: DoctorFacts.Network = .ok, _ edit: (inout DoctorFacts.PC) -> Void = { _ in }) -> DoctorFacts {
        var pc = DoctorFacts.PC(name: "Studio PC", isConnected: false, isNearby: false)
        edit(&pc)
        return DoctorFacts(network: network, pc: pc)
    }

    private func fix(_ result: DoctorResult?) -> DoctorFix? {
        if case let .problem(_, fix)? = result { fix } else { nil }
    }

    @Test("connected, everything works")
    func fine() {
        let results = DoctorCheck.results(facts { $0.isConnected = true })
        #expect(DoctorCheck.isAllFine(results))
        #expect(results.values.allSatisfy { $0 == .fine })
    }

    @Test("no Wi-Fi is the one problem, and what depends on it can't be told")
    func noWifi() {
        let results = DoctorCheck.results(facts(.noWifi))
        #expect(results[.wifi]?.isTrouble == true)
        #expect(results.values.filter(\.isTrouble).count == 1)
        #expect(results[.found] == .unknown && results[.answers] == .unknown)
    }

    @Test("refused in Settings leads there")
    func refused() {
        let results = DoctorCheck.results(facts(.refused))
        #expect(fix(results[.permission]) == .openSettings)
        #expect(results.values.filter(\.isTrouble).count == 1)
    }

    @Test("a PC that isn't there can be woken, when there's a way")
    func notFound() {
        #expect(fix(DoctorCheck.results(facts { $0.canWake = true })[.found]) == .wake)
        #expect(fix(DoctorCheck.results(facts())[.found]) == .tryAgain)
        var waiting = facts()
        waiting.isWaiting = true
        #expect(DoctorCheck.results(waiting)[.found] == .checking)
    }

    @Test("a PC that's there but silent is its firewall")
    func firewall() {
        let results = DoctorCheck.results(facts { $0.isNearby = true })
        #expect(results[.found] == .fine)
        #expect(fix(results[.answers]) == .tryAgain)
        #expect(results.values.filter(\.isTrouble).count == 1)
    }

    @Test("too old, removed and turned off each say so, once")
    func others() {
        let old = DoctorCheck.results(facts { $0.needsUpdate = true })
        #expect(fix(old[.version]) == .tryAgain && old.values.filter(\.isTrouble).count == 1)
        let removed = DoctorCheck.results(facts { $0.wasRemoved = true })
        #expect(fix(removed[.answers]) == .pairAgain && removed.values.filter(\.isTrouble).count == 1)
        let off = DoctorCheck.results(facts { $0.reconnects = false; $0.isNearby = true })
        #expect(fix(off[.answers]) == .tryAgain && off.values.filter(\.isTrouble).count == 1)
    }

    @Test("over the internet a refused network is still worth saying")
    func relayed() {
        let results = DoctorCheck.results(facts(.refused) { $0.isConnected = true; $0.isRelayed = true })
        #expect(results[.permission]?.isTrouble == true && results[.answers] == .fine)
    }

    @Test("without a PC the way is to pair one; background refresh is only a hint")
    func noPC() {
        var none = DoctorFacts(network: .ok, pc: nil)
        #expect(fix(DoctorCheck.results(none)[.found]) == .pair)
        none.refreshesInBackground = false
        if case .hint(_, .openSettings)? = DoctorCheck.results(none)[.refresh] {} else { Issue.record("not a hint") }
    }
}

@Suite("Reports and licences")
struct ReportTests {
    @Test("Next needs a few words or an area")
    func canGoOn() {
        var draft = ReportDraft()
        #expect(!draft.canGoOn)
        draft.area = .other
        #expect(!draft.canGoOn)
        draft.area = .files
        #expect(draft.canGoOn)
        draft = ReportDraft(text: "  \n")
        #expect(!draft.canGoOn)
        #expect(ReportDraft.Parts.all.rawValue == 31)
    }

    @Test("the notices file comes apart into one page for each crate, with the texts it shares")
    func notices() {
        let notices = LicenceNotice.parse("""
        Third-party notices
        ===================
        What the app is built with.

        Rust crates (2 in this build)
        ------------------------------

        alpha 1.0.0  ·  MIT
        https://example.com/alpha
        --- alpha (LICENSE): license text 1, below ---

        beta 2.1.0  ·  Apache-2.0

        --- beta (LICENSE) ---
        Beta's own text

        License texts several crates share
        -----------------------------------

        --- License text 1 ---
        Permission is hereby granted
        """)
        #expect(notices.map(\.title) == ["Third-party notices", "alpha 1.0.0  ·  MIT", "beta 2.1.0  ·  Apache-2.0"])
        #expect(notices[1].text.contains("Permission is hereby granted"))
        #expect(notices[2].text.contains("Beta's own text") && !notices[2].text.contains("Permission"))
    }

    @Test("a licence's own title between two rules starts no page of its own")
    func noticesWithATitleInside() {
        let notices = LicenceNotice.parse("""
        Fonts
        -----
        A Font, under its licence:

        -----------------------------------------------------------
        A FONT LICENCE Version 1.1
        -----------------------------------------------------------

        Its terms
        """)
        #expect(notices.map(\.title) == ["Fonts"])
        #expect(notices.first?.text.contains("A FONT LICENCE Version 1.1") == true)
        #expect(notices.first?.text.contains("Its terms") == true)
    }
}
