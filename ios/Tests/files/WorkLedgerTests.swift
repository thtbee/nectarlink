// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Testing
@testable import NectarLink

@Suite("WorkLedger")
struct WorkLedgerTests {
    let start = Date(timeIntervalSince1970: 1000)

    func piece(_ step: WorkLedger.Step, total: Int64 = 100, gathers: Bool = false, incoming: Bool = false) -> WorkLedger.Piece {
        .init(pc: "pc", incoming: incoming, files: 1, total: total, gathers: gathers, step: step)
    }

    @Test func theWayOfASendGoesFromNothingToAll() {
        #expect(piece(.gathering(0), gathers: true).part == 0)
        #expect(piece(.gathering(1), gathers: true).part == 0.3)
        #expect(abs(piece(.reading(50), gathers: true).part - 0.35) < 0.0001)
        #expect(abs(piece(.moving(100), gathers: true).part - 1) < 0.0001)
        #expect(piece(.moving(50), incoming: true).part == 0.5)
        #expect(piece(.moving(50), total: 0).part == 0.1)
    }

    @Test func progressNeverGoesBack() {
        var ledger = WorkLedger(now: start)
        ledger.set("a", piece(.moving(50), incoming: true), now: start)
        let half = ledger.completed
        #expect(half == WorkLedger.units / 2)
        ledger.set("b", piece(.moving(0), total: 1000, incoming: true), now: start)
        #expect(ledger.completed == half)
        ledger.set("a", piece(.waiting), now: start)
        #expect(ledger.completed == half)
        ledger.end("a", now: start)
        ledger.set("b", piece(.moving(1000), total: 1000, incoming: true), now: start)
        #expect(ledger.completed == WorkLedger.units)
    }

    @Test func aByteOfALargeFileStillCounts() {
        var ledger = WorkLedger(now: start)
        let total: Int64 = 50_000_000_000
        ledger.set("a", piece(.moving(1_000_000), total: total, incoming: true), now: start)
        let before = ledger.completed
        ledger.set("a", piece(.moving(2_000_000), total: total, incoming: true), now: start)
        #expect(ledger.completed > before)
    }

    @Test func itStallsWhenNothingMovesForTwentySeconds() {
        var ledger = WorkLedger(now: start)
        #expect(!ledger.isStalled(now: start + 100))
        ledger.set("a", piece(.moving(1)), now: start)
        #expect(!ledger.isStalled(now: start + 19))
        #expect(ledger.isStalled(now: start + 20))
        // The same again isn't movement, and neither is starting to wait.
        ledger.set("a", piece(.moving(1)), now: start + 15)
        ledger.set("a", piece(.waiting), now: start + 16)
        #expect(ledger.isStalled(now: start + 20))
        ledger.set("a", piece(.reading(5)), now: start + 21)
        #expect(!ledger.isStalled(now: start + 40))
    }

    @Test func gatheredPhotosBecomeATransfer() {
        var ledger = WorkLedger(now: start)
        ledger.set("job", piece(.gathering(1), gathers: true), now: start)
        ledger.rename("job", to: "transfer")
        #expect(ledger.pieces.keys.sorted() == ["transfer"])
        ledger.rename("gone", to: "x")
        #expect(ledger.pieces.count == 1)
    }

    @Test func aTransferSaysWhereItIs() {
        var transfer = PreviewModel.transfer("t", .outgoing, ["a"], total: 10, done: 4, .running)
        #expect(WorkLedger.Piece(transfer, gathered: false).step == .moving(4))
        transfer.status = .waiting
        #expect(WorkLedger.Piece(transfer, gathered: false).step == .waiting)
        transfer.reading = 3
        #expect(WorkLedger.Piece(transfer, gathered: false).step == .reading(3))
        transfer.status = .paused
        #expect(WorkLedger.Piece(transfer, gathered: true).step == .waiting)
    }

    @Test func filesAreCountedAsTheirBytesGo() {
        let sizes: [Int64] = [10, 0, 5]
        #expect(SendJob.filesDone(sizes, bytes: 0) == 0)
        #expect(SendJob.filesDone(sizes, bytes: 9) == 0)
        #expect(SendJob.filesDone(sizes, bytes: 10) == 2)
        #expect(SendJob.filesDone(sizes, bytes: 15) == 3)
        #expect(SendJob.filesDone([], bytes: 5) == 0)
    }
}
