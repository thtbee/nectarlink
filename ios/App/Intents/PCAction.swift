// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents
import Foundation
import NectarlinkShared

/// Something a Shortcut, Siri or a Control does on a PC.
enum PCAction: Equatable, Sendable {
    case lock
    case wake
    /// Rings the PC, or stops it when it's ringing.
    case ring
    case tile(String)
    case clipboard
    case text(String)
    case link(URL)
    case files([URL], names: [String])

    /// The Control that does it, for `ControlNotes`.
    var control: String? {
        switch self {
        case .lock: "lock"
        case .wake: "wake"
        case .ring: "ring"
        case .tile: "tile"
        case .clipboard: "clipboard"
        case .text, .link, .files: nil
        }
    }
}

/// Whether the PC has it, or gets it later.
enum PCActionResult: Equatable, Sendable {
    case done
    /// The PC isn't there.
    case waiting
    /// A part has gone, and the rest needs the app to be opened: iOS gives a Shortcut only so long.
    case unfinished
}

/// Why it didn't work, in words Shortcuts and Siri show and say.
struct PCActionError: Error, Equatable, CustomLocalizedStringResourceConvertible {
    let text: String

    init(_ text: String) {
        self.text = text
    }

    var localizedStringResource: LocalizedStringResource { "\(text)" }

    static func noAnswer(_ pc: String) -> PCActionError {
        PCActionError(String(localized: "intent.no_answer", defaultValue: "\(pc) didn't answer."))
    }

    static var noPC: PCActionError {
        PCActionError(String(localized: "intent.no_pc", defaultValue: "Open NectarLink to pair a PC first."))
    }

    static var openFirst: PCActionError {
        PCActionError(String(localized: "intent.open_first", defaultValue: "Open NectarLink once first, so it can find your PC."))
    }

    static var noTile: PCActionError {
        PCActionError(String(localized: "intent.no_tile", defaultValue: "Choose a Deck tile first."))
    }
}

/// Does the actions. Only the app has the core, so only the app sets this, as it starts. The
/// widget extension has the same intents and never one of these: iOS runs them in the app.
@MainActor
enum PCActionDesk {
    ///
    /// `progress` is there when iOS lets it take as long as it needs: it hears how far it is,
    /// from 0 to 1.
    static var run: (@MainActor (PCAction, _ pc: String, _ progress: (@MainActor (Double) -> Void)?) async throws -> PCActionResult)?

    /// Called after an action, for what shows a note to be drawn again. Set with `run`.
    static var ended: (@MainActor () -> Void)?

    /// Does `action` on `pc`, or on the PC in use, and leaves a note for its Control and widget.
    @discardableResult
    static func perform(
        _ action: PCAction, on pc: String?, snapshot: Snapshot? = .read(), group: URL? = AppGroup.container,
        progress: (@MainActor (Double) -> Void)? = nil
    ) async throws -> PCActionResult {
        let notes = group.map(ControlNotes.init(group:))
        defer { if action.control != nil { ended?() } }
        do {
            guard let snapshot, let target = pc.map({ id in snapshot.pcs.first { $0.id == id } }) ?? snapshot.selectedPC else { throw PCActionError.noPC }
            // iOS asks about the local network once, and only while the app is on screen.
            guard snapshot.connectedOnce, let run else { throw PCActionError.openFirst }
            let result = try await run(action, target.id, progress)
            if let control = action.control { notes?.write(nil, control: control) }
            return result
        } catch {
            if let control = action.control {
                notes?.write((error as? PCActionError)?.text ?? String(localized: "problem.other", defaultValue: "That didn't work. Try again."), control: control)
            }
            throw error
        }
    }
}
