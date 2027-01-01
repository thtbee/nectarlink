// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// A NectarLink pairing link, as a PC shows it in its QR code (`docs/protocol/v0.md` §9.1):
/// `nectarlink://pair?v=0&id=…&s=…&n=…`.
///
/// Only read to know that it's ours and which PC it names: the core checks everything.
struct PairingLink: Hashable, Sendable {
    static let scheme = "nectarlink"

    /// The whole link, for the core.
    let text: String
    let peer: String
    /// What the link says the PC is called. Anyone can make a link: it's shown, never trusted.
    let name: String?

    init?(_ text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.count <= 2048,
              var parts = URLComponents(string: text),
              parts.scheme?.lowercased() == Self.scheme,
              parts.host?.lowercased() == "pair",
              // A PC writes its link as a web form does: a plus is a space there, and "%2B" a plus.
              let query = parts.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%20")
        else { return nil }
        parts.percentEncodedQuery = query
        guard let peer = parts.queryItems?.first(where: { $0.name == "id" })?.value, !peer.isEmpty else { return nil }
        self.text = text
        self.peer = peer
        let name = parts.queryItems?.first { $0.name == "n" }?.value?
            .components(separatedBy: .controlCharacters).joined()
            .trimmingCharacters(in: .whitespaces)
        self.name = name.flatMap { $0.isEmpty ? nil : String($0.prefix(64)) }
    }
}
