// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkDesign

/// A button beside or under the PC's picture. The user picks which there are, and their order.
enum ScreenButton: Hashable, Sendable {
    case mode, leftClick, rightClick, taskView, keyboard, escape, copy, paste, switchWindow, undo
    /// A tile of the PC's Deck.
    case deck(String)

    static let ready: [ScreenButton] = [.mode, .leftClick, .rightClick, .taskView, .keyboard, .escape, .copy, .paste, .switchWindow, .undo]

    /// How it's kept.
    var name: String {
        switch self {
        case .mode: "mode"
        case .leftClick: "left_click"
        case .rightClick: "right_click"
        case .taskView: "task_view"
        case .keyboard: "keyboard"
        case .escape: "escape"
        case .copy: "copy"
        case .paste: "paste"
        case .switchWindow: "switch_window"
        case .undo: "undo"
        case let .deck(id): "deck:\(id)"
        }
    }

    init?(name: String) {
        if name.hasPrefix("deck:") {
            let id = String(name.dropFirst(5))
            guard !id.isEmpty else { return nil }
            self = .deck(id)
        } else if let known = Self.ready.first(where: { $0.name == name }) {
            self = known
        } else {
            return nil
        }
    }

    var title: String {
        switch self {
        case .mode: String(localized: "screen.mode", defaultValue: "Touch or pointer")
        case .leftClick: String(localized: "screen.left_click", defaultValue: "Left click")
        case .rightClick: String(localized: "remote.right_click", defaultValue: "Right-click")
        case .taskView: "Task View"
        case .keyboard: String(localized: "remote.keyboard", defaultValue: "Keyboard")
        case .escape: "Esc"
        case .copy: String(localized: "remote.key.copy", defaultValue: "Copy")
        case .paste: String(localized: "remote.key.paste", defaultValue: "Paste")
        case .switchWindow: String(localized: "deck.switch_window", defaultValue: "Switch window")
        case .undo: String(localized: "remote.key.undo", defaultValue: "Undo")
        case .deck: String(localized: "deck.title", defaultValue: "Deck")
        }
    }

    var icon: NLIcon {
        switch self {
        case .mode: .pointer
        case .leftClick: .click
        case .rightClick: .rightClick
        case .taskView: .taskView
        case .keyboard: .keyboard
        case .escape: .escape
        case .copy: .copy
        case .paste: .paste
        case .switchWindow: .windows
        case .undo: .undo
        case .deck: .deck
        }
    }

    /// What it presses on the PC, for those that only do that.
    var input: RemoteInput? {
        switch self {
        case .taskView: .screenKey("recents")
        case .escape: .key("escape", [])
        case .copy: .key("copy", [])
        case .paste: .key("paste", [])
        case .switchWindow: .key("tab", [.alt])
        case .undo: .key("undo", [])
        case .mode, .leftClick, .rightClick, .keyboard, .deck: nil
        }
    }
}

/// How somebody set up the viewer for one PC.
struct ScreenSetup: Codable, Equatable, Sendable {
    private var names: [String]
    /// The touchpad under the picture, with the iPhone upright.
    var hasTouchpad = true
    var mode = "touch"

    init() { names = ScreenButton.ready.map(\.name) }

    var buttons: [ScreenButton] {
        get { names.compactMap(ScreenButton.init) }
        set { names = newValue.map(\.name) }
    }

    private static func key(_ pc: String) -> String { "screen.setup.\(pc)" }

    static func load(_ pc: String, from defaults: UserDefaults = .standard) -> ScreenSetup {
        defaults.data(forKey: key(pc)).flatMap { try? JSONDecoder().decode(ScreenSetup.self, from: $0) } ?? ScreenSetup()
    }

    func save(_ pc: String, in defaults: UserDefaults = .standard) {
        if self == ScreenSetup() {
            defaults.removeObject(forKey: Self.key(pc))
        } else if let data = try? JSONEncoder().encode(self) {
            defaults.set(data, forKey: Self.key(pc))
        }
    }
}
