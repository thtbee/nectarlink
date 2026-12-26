// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// What the person says, and what they let the report have.
struct ReportDraft: Equatable, Sendable {
    enum Area: String, CaseIterable, Identifiable, Sendable {
        case connection, clipboard, files, audio, other

        var id: Self { self }
        /// The core's name for it.
        var name: String { rawValue }

        var title: String {
            switch self {
            case .connection: String(localized: "report.area_connection", defaultValue: "Connection")
            case .clipboard: String(localized: "report.area_clipboard", defaultValue: "Clipboard")
            case .files: String(localized: "report.area_files", defaultValue: "Files and photos")
            case .audio: String(localized: "report.area_audio", defaultValue: "Sound and music")
            case .other: String(localized: "report.area_other", defaultValue: "Something else")
            }
        }
    }

    /// The parts a report can leave out, by their bit in `report_prepare`.
    struct Parts: OptionSet, Hashable, Sendable {
        let rawValue: Int32
        static let devices = Parts(rawValue: 1)
        static let checks = Parts(rawValue: 2)
        static let health = Parts(rawValue: 4)
        static let crashes = Parts(rawValue: 8)
        static let log = Parts(rawValue: 16)
        static let all: Parts = [.devices, .checks, .health, .crashes, .log]
    }

    /// The longest description the core keeps.
    static let longest = 4_000
    static let longestArea = 60

    var area: Area?
    var otherArea = ""
    var text = ""
    var justNow = true
    var parts = Parts.all

    var canGoOn: Bool {
        !text.allSatisfy(\.isWhitespace) || (area != nil && area != .other)
    }
}
