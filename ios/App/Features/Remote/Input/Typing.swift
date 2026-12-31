// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// What changed in the phone's typing field, as keys for the PC: delete `backspaces`
/// characters at the cursor, then type `added`. The field keeps what was typed so the keyboard
/// can autocorrect and stay on its symbols page; a word it corrects ("teh" to "the") comes out
/// as backspaces and the new word.
struct TypingDiff: Equatable, Sendable {
    var backspaces: Int
    var added: String

    init(backspaces: Int, added: String) {
        self.backspaces = backspaces
        self.added = added
    }

    /// Compared by Unicode scalar, because that's what a Backspace takes away on the PC. An
    /// emoji is never split in two: scalars are whole, unlike UTF-16.
    init(from old: String, to new: String) {
        let before = Array(old.unicodeScalars)
        let after = Array(new.unicodeScalars)
        var same = 0
        while same < before.count, same < after.count, before[same] == after[same] { same += 1 }
        backspaces = before.count - same
        var rest = String.UnicodeScalarView()
        rest.append(contentsOf: after[same...])
        added = String(rest)
    }
}

/// Typed text cut into pieces the protocol takes.
enum RemoteText {
    /// One `remote.input` text is 1 to 256 bytes (`docs/protocol/remote.md` §3).
    static let maxBytes = 256

    /// What to send for `text`, in order: its text in pieces cut between characters, and each
    /// line break and tab as the key it is. Other control characters are left out.
    static func inputs(for text: String) -> [RemoteInput] {
        var out: [RemoteInput] = []
        var piece = String.UnicodeScalarView()
        var bytes = 0
        func flush() {
            guard bytes > 0 else { return }
            out.append(.text(String(piece)))
            piece = String.UnicodeScalarView()
            bytes = 0
        }
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\n":
                flush()
                out.append(.key("enter", []))
            case "\t":
                flush()
                out.append(.key("tab", []))
            default:
                if scalar.properties.generalCategory == .control { continue }
                let size = UTF8.width(scalar)
                if bytes + size > maxBytes { flush() }
                piece.append(scalar)
                bytes += size
            }
        }
        flush()
        return out
    }
}
