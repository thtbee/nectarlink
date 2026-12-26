// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore

/// What's being sent and received right now and how far it is, as one piece of work.
///
/// iOS lets the app go on after the user left it only while its progress moves, and shows
/// that progress. This adds up what the files are at, and notices when nothing moves.
struct WorkLedger: Equatable, Sendable {
    /// Nothing moved for this long: the app gives its time back and goes on later.
    static let patience: TimeInterval = 20
    /// Units of the whole, fine enough that a slow, very large file still moves it each second.
    static let units: Int64 = 1_000_000
    /// Counted for something whose size isn't known yet.
    static let unknownSize: Int64 = 50_000_000

    enum Step: Equatable, Sendable {
        /// Taking photos out of the library or files out of iCloud, 0 to 1.
        case gathering(Double)
        /// The core reads the files to check them.
        case reading(UInt64)
        case moving(UInt64)
        case waiting
    }

    struct Piece: Equatable, Sendable {
        var pc: String
        var incoming: Bool
        var files: Int
        var total: Int64
        /// It has to be gathered first, so that's part of its way.
        var gathers: Bool
        var step: Step

        /// How much of it is behind us, 0 to 1.
        var part: Double {
            let gathering = gathers ? 0.3 : 0
            let reading = incoming ? 0 : 0.1
            func share(_ done: UInt64) -> Double { total > 0 ? min(1, Double(done) / Double(total)) : 0 }
            return switch step {
            case .gathering(let fraction): gathering * min(1, max(0, fraction))
            case .reading(let done): gathering + reading * share(done)
            case .moving(let done): gathering + reading + (1 - gathering - reading) * share(done)
            case .waiting: gathering
            }
        }
    }

    private(set) var pieces: [String: Piece] = [:]
    /// What ended since the work began: the whole doesn't jump back when one of several is done.
    private var finished: Double = 0
    private var best: Int64 = 0
    private(set) var lastMove: Date

    init(now: Date = .now) {
        lastMove = now
    }

    var isEmpty: Bool { pieces.isEmpty }

    /// Of `units`, how much is done. Never goes down while the work lasts.
    var completed: Int64 { best }

    mutating func set(_ id: String, _ piece: Piece, now: Date = .now) {
        let old = pieces[id]
        pieces[id] = piece
        if old == nil || (old?.step != piece.step && piece.step != .waiting) { lastMove = now }
        settle()
    }

    /// The same piece under another name: photos that were gathered are now a transfer.
    mutating func rename(_ id: String, to new: String) {
        guard let piece = pieces.removeValue(forKey: id) else { return }
        pieces[new] = piece
    }

    mutating func end(_ id: String, now: Date = .now) {
        guard let piece = pieces.removeValue(forKey: id) else { return }
        finished += Self.weight(piece)
        lastMove = now
        settle()
    }

    /// Waiting starts now: the app was just given time.
    mutating func touch(now: Date = .now) {
        lastMove = now
    }

    /// Starts counting anew once everything is over.
    mutating func reset(now: Date = .now) {
        self = WorkLedger(now: now)
    }

    func isStalled(now: Date = .now) -> Bool {
        !pieces.isEmpty && now.timeIntervalSince(lastMove) >= Self.patience
    }

    private static func weight(_ piece: Piece) -> Double {
        Double(piece.total > 0 ? piece.total : unknownSize)
    }

    private mutating func settle() {
        let whole = finished + pieces.values.reduce(0) { $0 + Self.weight($1) }
        guard whole > 0 else { return }
        let done = finished + pieces.values.reduce(0) { $0 + Self.weight($1) * $1.part }
        // Something new makes the whole larger: hold still until the rest has caught up.
        best = max(best, min(Self.units, Int64(done / whole * Double(Self.units))))
    }
}

extension WorkLedger.Piece {
    /// A transfer as the core reports it. `gathered` when its files were taken out of the
    /// photo library or iCloud before.
    init(_ transfer: Transfer, gathered: Bool) {
        let step: WorkLedger.Step = switch transfer.status {
        case .running: .moving(transfer.done)
        case .waiting where transfer.reading != nil: .reading(transfer.reading ?? 0)
        default: .waiting
        }
        self.init(
            pc: transfer.deviceId, incoming: transfer.direction == .incoming, files: Int(transfer.files),
            total: Int64(clamping: transfer.total), gathers: gathered, step: step
        )
    }
}
