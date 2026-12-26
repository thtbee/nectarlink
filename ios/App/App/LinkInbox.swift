// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CryptoKit
import Foundation

/// Decides whether a link that opened the app is new.
///
/// iOS may hand the app an old link again when it starts it another time. A pairing link
/// from an hour ago mustn't bring up a question nobody asked for. What tells the two apart:
/// a PC shows a new code every five minutes, so the same link later than that is an old one.
struct LinkInbox {
    static let key = "handledLinks"
    /// How long a PC's code is valid (`PAIRING_TTL` in the core).
    static let lifetime: TimeInterval = 5 * 60
    private static let kept = 8

    let defaults: UserDefaults

    /// Whether to ask the user about `link`, which is remembered as handled from here on.
    /// - Parameter atStart: The link came with the app's start, not while it was running.
    func take(_ link: PairingLink, atStart: Bool, now: Date = .now) -> Bool {
        let mark = Self.mark(link)
        let before = handled[mark].map { now.timeIntervalSince1970 - $0 }
        // The first time counts, or an old link handed over again and again stays young.
        if before == nil { keep(mark, at: now.timeIntervalSince1970) }
        guard atStart, let before else { return true }
        return before < Self.lifetime
    }

    /// `link` led to a pairing: it's used up, however new it is.
    func finish(_ link: PairingLink) {
        keep(Self.mark(link), at: 0)
    }

    private var handled: [String: Double] {
        defaults.dictionary(forKey: Self.key) as? [String: Double] ?? [:]
    }

    private func keep(_ mark: String, at time: Double) {
        var handled = handled
        handled[mark] = nil
        for old in handled.sorted(by: { $0.value > $1.value }).dropFirst(Self.kept - 1) { handled[old.key] = nil }
        handled[mark] = time
        defaults.set(handled, forKey: Self.key)
    }

    /// The link has a secret in it: only its hash is kept.
    private static func mark(_ link: PairingLink) -> String {
        Data(SHA256.hash(data: Data(link.text.utf8))).hex
    }
}
