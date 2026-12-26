// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// One round of backing up: this iPhone stays awake while its PCs look for new photos and copy
/// them. Keeps track of how far each PC is, and when waiting longer is no use.
struct BackupRound: Equatable, Sendable {
    typealias Instant = ContinuousClock.Instant

    struct Limits: Equatable, Sendable {
        /// For a PC to connect, or to come back.
        var reach = Duration.seconds(20)
        /// For a PC to say anything after it was asked.
        var answer = Duration.seconds(15)
        /// Before a PC is believed that says it's done without having looked: that may be about the time before.
        var doubt = Duration.seconds(3)
        /// With nothing moving. A large video may have to come from iCloud first.
        var standstill = Duration.seconds(10 * 60)
    }

    enum Result: Equatable, Sendable {
        case finished
        /// The PC only copies on the same network.
        case wifi
        case off, denied, full, folder, failed
        case unreachable
        /// Connected, but it said nothing: its app may be too old.
        case noAnswer
        case standstill
        /// iOS took the time back, or the user stopped it.
        case stopped
    }

    /// An end a PC spoke of that it may not mean yet.
    fileprivate struct Doubt: Equatable, Sendable {
        let result: Result
        let at: Instant
    }

    fileprivate struct Part: Equatable, Sendable {
        let pc: String
        var isConnected: Bool
        /// When something last happened with this PC.
        var since: Instant
        var asked: Instant?
        var answered = false
        var worked = false
        var doubt: Doubt?
        var planned = 0
        var copied = 0
        /// How much of the photo under way is done, 0 to 1.
        var fraction = 0.0
        var result: Result?
    }

    private let limits: Limits
    private var parts: [Part]
    private var wasStopped = false
    /// The bar never goes back.
    private var highest: Int64 = 0

    /// For a progress bar: a photo counts as this many units, so that a long video moves it too.
    static let photo: Int64 = 1000

    init(pcs: [(id: String, isConnected: Bool)], limits: Limits = Limits(), now: Instant = .now) {
        self.limits = limits
        parts = pcs.map { Part(pc: $0.id, isConnected: $0.isConnected, since: now) }
    }

    // MARK: How far it is

    var isOver: Bool { wasStopped || parts.allSatisfy { $0.result != nil } }

    /// What to tell the user in the end: that it worked if it did anywhere, else what a PC
    /// that answered said.
    var result: Result {
        if wasStopped { return .stopped }
        let results = parts.compactMap(\.result)
        if results.contains(.finished) { return .finished }
        return results.first { ![.unreachable, .noAnswer].contains($0) } ?? results.first ?? .unreachable
    }

    /// Photos still to copy, on all PCs.
    var left: Int { parts.filter { $0.result == nil }.reduce(0) { $0 + $1.planned - $1.copied } }
    /// Photos copied in this round.
    var copied: Int { parts.reduce(0) { $0 + $1.copied } }

    /// The part that's done, or nil while no PC has said how much there is.
    var fraction: Double? {
        let total = total
        return total == 0 ? nil : Double(highest) / Double(total)
    }

    var completed: Int64 { highest }
    var total: Int64 { Int64(parts.reduce(0) { $0 + $1.planned }) * Self.photo }

    private var done: Int64 {
        parts.reduce(0) { $0 + Int64($1.copied) * Self.photo + Int64(min(max($1.fraction, 0), 1) * Double(Self.photo)) }
    }

    // MARK: What happens

    /// PCs to ask for a look now.
    var toAsk: [String] { parts.filter { $0.isConnected && $0.asked == nil && $0.result == nil }.map(\.pc) }

    mutating func asked(_ pc: String, now: Instant = .now) {
        change(pc) { part in
            part.asked = now
            part.since = now
            part.doubt = nil
        }
    }

    /// The PC couldn't be asked.
    mutating func cantAsk(_ pc: String) {
        change(pc) { $0.result = .noAnswer }
    }

    mutating func linked(_ pc: String, _ isConnected: Bool, now: Instant = .now) {
        change(pc) { part in
            guard part.isConnected != isConnected else { return }
            part.isConnected = isConnected
            part.since = now
            // Asked again when it's back: what it was asked before is forgotten there.
            part.asked = nil
            part.answered = false
            part.worked = false
            part.doubt = nil
            part.fraction = 0
        }
    }

    mutating func heard(_ pc: String, _ status: BackupStatus, now: Instant = .now) {
        change(pc) { part in
            guard part.asked != nil else { return }
            part.answered = true
            part.since = now
            part.doubt = nil
            switch status.step {
            case .waiting: part.worked = true
            case .looking:
                part.worked = true
                part.fraction = 0
            case .copying:
                part.worked = true
                let left = max(status.left, 0)
                if left != part.planned - part.copied { part.fraction = 0 }
                if left > part.planned - part.copied {
                    // More than was known: new photos, or the first word of how many there are.
                    part.planned = part.copied + left
                } else {
                    part.copied = part.planned - left
                }
            case .done: part.end(.finished, now)
            case .wifi: part.end(.wifi, now)
            case .off: part.end(.off, now)
            case .denied: part.end(.denied, now)
            case .full: part.end(.full, now)
            case .folder: part.end(.folder, now)
            case .failed: part.end(.failed, now)
            }
        }
    }

    /// The photo under way came this far, 0 to 1. `pc` is nil when it's still on its way from iCloud.
    mutating func moved(_ pc: String?, _ fraction: Double, now: Instant = .now) {
        let going = parts.filter { $0.result == nil && $0.planned > $0.copied }.map(\.pc)
        for id in going where pc == nil || id == pc {
            change(id) { part in
                part.since = now
                part.fraction = max(part.fraction, min(fraction, 0.99))
            }
        }
    }

    mutating func stop() {
        wasStopped = true
    }

    /// Time went by: gives up on PCs there's nothing to wait for with.
    mutating func tick(now: Instant = .now) {
        for index in parts.indices where parts[index].result == nil {
            let part = parts[index]
            let waited = part.since.duration(to: now)
            if !part.isConnected {
                if waited > limits.reach { parts[index].result = .unreachable }
            } else if let doubt = part.doubt {
                if doubt.at.duration(to: now) > limits.doubt { parts[index].result = doubt.result }
            } else if part.asked != nil, !part.answered {
                if waited > limits.answer { parts[index].result = .noAnswer }
            } else if waited > limits.standstill {
                parts[index].result = .standstill
            }
        }
    }

    private mutating func change(_ pc: String, _ edit: (inout Part) -> Void) {
        guard let index = parts.firstIndex(where: { $0.pc == pc && $0.result == nil }) else { return }
        edit(&parts[index])
        highest = min(max(highest, done), total)
    }
}

private extension BackupRound.Part {
    /// The PC says it's through. After it was seen at work that's the end.
    mutating func end(_ result: BackupRound.Result, _ now: BackupRound.Instant) {
        guard worked else {
            doubt = BackupRound.Doubt(result: result, at: now)
            return
        }
        if result == .finished { copied = planned }
        fraction = 0
        self.result = result
    }
}
