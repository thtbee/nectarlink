// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// A place in the app that a widget opens. It only ever shows something: any app can open such
/// a link, so none does anything.
public enum AppLink: Equatable, Hashable, Sendable {
    /// A PC's Deck, by the PC's ID.
    case deck(String)
    /// Home, with this PC in use.
    case pc(String)
    case pair

    private static let scheme = "nectarlink"
    private static let host = "show"

    public var url: URL? {
        var parts = URLComponents()
        parts.scheme = Self.scheme
        parts.host = Self.host
        switch self {
        case .deck(let pc):
            parts.path = "/deck"
            parts.queryItems = [URLQueryItem(name: "pc", value: pc)]
        case .pc(let pc):
            parts.path = "/pc"
            parts.queryItems = [URLQueryItem(name: "pc", value: pc)]
        case .pair: parts.path = "/pair"
        }
        return parts.url
    }

    public init?(_ url: URL) {
        guard url.scheme?.lowercased() == Self.scheme, let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.host?.lowercased() == Self.host
        else { return nil }
        let pc = parts.queryItems?.first { $0.name == "pc" }?.value.flatMap { $0.isEmpty ? nil : $0 }
        switch (parts.path, pc) {
        case ("/deck", let pc?): self = .deck(pc)
        case ("/pc", let pc?): self = .pc(pc)
        case ("/pair", _): self = .pair
        default: return nil
        }
    }
}
