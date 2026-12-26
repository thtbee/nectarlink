// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkDesign
import NectarlinkShared
import Testing
@testable import NectarLink

@Suite("Widgets")
struct WidgetTests {
    private let now = Date(timeIntervalSince1970: 1_790_000_000)

    private func pc(_ id: String, link: Snapshot.Link = .offline, seen: Date? = nil, tiles: Int = 0) -> Snapshot.PC {
        Snapshot.PC(
            id: id, name: "PC \(id)", os: "windows", link: link, lastSeenMs: seen.map { Int64($0.timeIntervalSince1970 * 1000) },
            deck: (0..<tiles).map { Snapshot.Tile(id: "t\($0)", label: "Tile \($0)", icon: "lock", page: "") }
        )
    }

    private func snapshot(_ pcs: [Snapshot.PC], selected: String? = nil, written: Date) -> Snapshot {
        Snapshot(writtenMs: Int64(written.timeIntervalSince1970 * 1000), connectedOnce: true, selected: selected, pcs: pcs)
    }

    /// A widget can't know that a PC is connected: it's as old as what the app wrote.
    @Test func aPCThatWasConnectedIsAsOldAsTheSnapshot() {
        let hourAgo = now.addingTimeInterval(-3600), dayAgo = now.addingTimeInterval(-86_400)
        let all = snapshot([pc("a", link: .connected, seen: dayAgo), pc("b", seen: dayAgo), pc("c")], written: hourAgo)
        let seen = ["a", "b", "c"].map { PCEntry.timeline(all, chosen: $0, note: nil, now: now)[0].pc?.seen }
        #expect(seen == [hourAgo, dayAgo, nil])
    }

    @Test func showsTheChosenPCOrTheOneInUse() {
        let all = snapshot([pc("a"), pc("b")], selected: "b", written: now)
        #expect(PCEntry.timeline(all, chosen: nil, note: nil, now: now)[0].pc?.id == "b")
        #expect(PCEntry.timeline(all, chosen: "a", note: nil, now: now)[0].pc?.id == "a")
        // Unpaired since: not another PC in its place, or a tap would lock the wrong one.
        #expect(PCEntry.timeline(all, chosen: "gone", note: nil, now: now)[0].pc == nil)
        #expect(PCEntry.timeline(nil, chosen: nil, note: nil, now: now)[0].pc == nil)
    }

    @Test func aNoteGoesByItself() {
        let entries = PCEntry.timeline(snapshot([pc("a")], written: now), chosen: nil, note: "No answer.", now: now)
        #expect(entries.map(\.note) == ["No answer.", nil])
        #expect(entries[1].date == now.addingTimeInterval(ControlNotes.lifetime))
        let deck = DeckEntry.timeline(snapshot([pc("a", tiles: 1)], written: now), chosen: [], room: 4, note: "No answer.", now: now)
        #expect(deck.map(\.note) == ["No answer.", nil] && deck.allSatisfy { $0.tiles.count == 1 })
    }

    @Test func theDeckHasTheFirstTilesOrTheChosenOnes() {
        let all = snapshot([pc("a", tiles: 9), pc("b", tiles: 2)], written: now)
        let first = DeckEntry.timeline(all, chosen: [], room: 4, note: nil, now: now)[0]
        #expect(first.tiles.map(\.id) == ["a/t0", "a/t1", "a/t2", "a/t3"] && first.pc?.id == "a")
        // Of two PCs, no name is right for all. One that's gone from the Deck is left out.
        let mixed = DeckEntry.timeline(all, chosen: ["b/t1", "a/t8", "a/gone", "c/t0"], room: 4, note: nil, now: now)[0]
        #expect(mixed.tiles.map(\.id) == ["b/t1", "a/t8"] && mixed.pc == nil)
        #expect(DeckEntry.timeline(nil, chosen: [], room: 4, note: nil, now: now)[0].tiles.isEmpty)
    }

    @Test func linksOnlyEverShowSomething() throws {
        for link in [AppLink.pair, .pc("a b&c"), .deck("studio")] {
            #expect(AppLink(try #require(link.url)) == link)
        }
        for text in ["nectarlink://show/deck", "nectarlink://show/deck?pc=", "nectarlink://show/other?pc=a", "nectarlink://pair?v=0&id=a", "https://show/pair"] {
            #expect(try AppLink(#require(URL(string: text))) == nil, "\(text)")
        }
    }

    @Test func theLookComesFromTheAppGroup() throws {
        let name = "widget-look-tests"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        #expect(AppGroup.appearance(in: defaults) == NLAppearance())
        let chosen = NLAppearance(look: .graphite, mode: .dark)
        defaults.set(try JSONEncoder().encode(chosen), forKey: AppGroup.appearanceKey)
        #expect(AppGroup.appearance(in: defaults) == chosen)
    }

    /// A snapshot from before widgets says nothing about batteries, and is still read.
    @Test func anOlderSnapshotIsRead() throws {
        let old = #"{"version":1,"written_ms":5,"connected_once":true,"pcs":[{"id":"a","name":"PC","os":"linux","link":"offline","can_wake":false,"deck":[]}]}"#
        let snapshot = try JSONDecoder().decode(Snapshot.self, from: Data(old.utf8))
        #expect(snapshot.pcs.first?.battery == nil && snapshot.pcs.first?.seen(in: snapshot) == nil)
    }
}
