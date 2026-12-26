// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// Why the last tap on a Control didn't work, for the Control to say. The app writes it, the
/// widget extension reads it, and it's gone after a moment or with the next tap that works.
public struct ControlNotes: Sendable {
    public static let lifetime: TimeInterval = 20

    private struct Note: Codable {
        var text: String
        var time: Date
    }

    private let folder: URL

    /// `group` is the folder the app and its extensions share.
    public init(group: URL) {
        folder = group.appending(path: "controls", directoryHint: .isDirectory)
    }

    /// `text` is nil when it worked.
    public func write(_ text: String?, control: String, now: Date = .now) {
        let file = file(control)
        guard let text, let data = try? JSONEncoder().encode(Note(text: text, time: now)) else {
            try? FileManager.default.removeItem(at: file)
            return
        }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    public func read(control: String, now: Date = .now) -> String? {
        guard
            let data = try? Data(contentsOf: file(control)),
            let note = try? JSONDecoder().decode(Note.self, from: data)
        else { return nil }
        let age = now.timeIntervalSince(note.time)
        return age >= 0 && age < Self.lifetime ? note.text : nil
    }

    private func file(_ control: String) -> URL {
        folder.appending(path: "\(control).json")
    }
}
