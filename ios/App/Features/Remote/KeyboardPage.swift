// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkDesign
import SwiftUI
import UIKit

/// A key of the row over the keyboard.
struct RemoteKey: Identifiable, Sendable {
    /// Its name on the wire (`docs/protocol/remote.md` §3).
    let id: String
    let title: String
    var icon: NLIcon?
    let spoken: String
    /// A ready-made shortcut: it takes no Ctrl or Alt on top.
    var isShortcut = false

    static let escape = RemoteKey(id: "escape", title: "Esc", spoken: "Escape")
    static let tab = RemoteKey(id: "tab", title: "Tab", spoken: "Tab")
    static var enter: RemoteKey {
        let name = String(localized: "remote.key.enter", defaultValue: "Enter")
        return RemoteKey(id: "enter", title: name, spoken: name)
    }

    static var arrows: [RemoteKey] {
        [
            RemoteKey(id: "left", title: "", icon: .arrowLeft, spoken: String(localized: "remote.key.left", defaultValue: "Left arrow")),
            RemoteKey(id: "up", title: "", icon: .arrowUp, spoken: String(localized: "remote.key.up", defaultValue: "Up arrow")),
            RemoteKey(id: "down", title: "", icon: .arrowDown, spoken: String(localized: "remote.key.down", defaultValue: "Down arrow")),
            RemoteKey(id: "right", title: "", icon: .arrowRight, spoken: String(localized: "remote.key.right", defaultValue: "Right arrow")),
        ]
    }

    static var more: [RemoteKey] {
        [
            RemoteKey(id: "home", title: "Home", spoken: "Home"),
            RemoteKey(id: "end", title: "End", spoken: "End"),
            RemoteKey(id: "page_up", title: "PgUp", spoken: "Page up"),
            RemoteKey(id: "page_down", title: "PgDn", spoken: "Page down"),
            RemoteKey(id: "delete", title: "Del", spoken: "Delete"),
            shortcut("copy", String(localized: "remote.key.copy", defaultValue: "Copy")),
            shortcut("paste", String(localized: "remote.key.paste", defaultValue: "Paste")),
            shortcut("undo", String(localized: "remote.key.undo", defaultValue: "Undo")),
        ]
    }

    private static func shortcut(_ id: String, _ name: String) -> RemoteKey {
        RemoteKey(id: id, title: name, spoken: name, isShortcut: true)
    }

    var repeats: Bool { ["left", "right", "up", "down", "delete", "page_up", "page_down"].contains(id) }
}

extension KeyModifier {
    var title: String {
        switch self {
        case .ctrl: "Ctrl"
        case .alt: "Alt"
        case .shift: "Shift"
        case .win: "Win"
        }
    }
}

struct KeyboardPage: View {
    let pc: PC
    let session: RemoteSession?
    let close: () -> Void

    @Environment(\.nlTheme) private var theme
    @Environment(\.dictation) private var dictation
    @State private var isTyping = false
    @State private var modifiers: [KeyModifier] = []

    var body: some View {
        VStack(spacing: NLSpace.sm) {
            Pad(pc: pc, session: session, showsHint: false)
                .frame(minHeight: 60)
            keys
            DictationLine(pc: pc)
            HStack(spacing: NLSpace.xs) {
                field
                DictateButton(session: session)
                if isTyping {
                    NLIconButton(.hideKeyboard, label: String(localized: "remote.close_keyboard", defaultValue: "Close the keyboard"), kind: .secondary) {
                        isTyping = false
                        close()
                    }
                    .accessibilityIdentifier("remote.close_keyboard")
                } else {
                    NLIconButton(.keyboard, label: String(localized: "remote.open_keyboard", defaultValue: "Open the keyboard"), kind: .secondary) {
                        isTyping = true
                    }
                }
            }
        }
        .onAppear { isTyping = session != nil }
        .onChange(of: session == nil) { _, isGone in isTyping = !isGone }
        .onDisappear { isTyping = false }
    }

    private var field: some View {
        let prompt = String(localized: "remote.type_on", defaultValue: "Type on \(pc.name)")
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        return TypingField(
            isTyping: $isTyping,
            modifiers: $modifiers,
            lost: session?.typingLost ?? 0,
            label: prompt,
            font: .preferredFont(forTextStyle: .body),
            textColor: theme.colors.text,
            send: {
                session?.send($0)
                dictation?.startOver()
            }
        )
        .background { shape.fill(theme.colors.card) }
        .overlay { shape.strokeBorder(isTyping ? theme.colors.primary : theme.colors.line, lineWidth: isTyping ? 2 : 1).allowsHitTesting(false) }
    }

    private var keys: some View {
        ScrollView(.horizontal) {
            HStack(spacing: NLSpace.xs) {
                ForEach(KeyModifier.allCases, id: \.self) { modifier in
                    let isOn = modifiers.contains(modifier)
                    KeyCap(title: modifier.title, isOn: isOn) {
                        if isOn { modifiers.removeAll { $0 == modifier } } else { modifiers.append(modifier) }
                    }
                    .accessibilityAddTraits(isOn ? [.isToggle, .isSelected] : .isToggle)
                }
                ForEach([RemoteKey.escape, RemoteKey.tab] + RemoteKey.arrows + RemoteKey.more) { key in
                    KeyCap(title: key.title, icon: key.icon) { press(key) }
                        .buttonRepeatBehavior(key.repeats ? .enabled : .disabled)
                        .accessibilityLabel(key.spoken)
                        .accessibilityIdentifier("remote.key.\(key.id)")
                }
            }
            .padding(.vertical, 1)
        }
        .scrollIndicators(.hidden)
        // The order of the keys on a keyboard, in every language.
        .environment(\.layoutDirection, .leftToRight)
    }

    private func press(_ key: RemoteKey) {
        session?.send(.key(key.id, key.isShortcut ? [] : modifiers))
        if !key.isShortcut { modifiers = [] }
    }
}

struct KeyCap: View {
    let title: String
    var icon: NLIcon?
    var isOn = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            if let icon { NLIconView(icon) } else { NLText(title, .callout, isName: true) }
        }
        .buttonStyle(Style(isOn: isOn))
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private struct Style: ButtonStyle {
        let isOn: Bool

        func makeBody(configuration: Configuration) -> some View {
            Look(isOn: isOn, configuration: configuration)
        }

        private struct Look: View {
            let isOn: Bool
            let configuration: Configuration
            @Environment(\.nlTheme) private var theme
            @Environment(\.isEnabled) private var isEnabled

            var body: some View {
                let shape = RoundedRectangle(cornerRadius: min(theme.shape.tile, 12), style: .continuous)
                let ink = theme.ink(.card)
                configuration.label
                    .foregroundStyle(isOn ? theme.colors.onPrimary : isEnabled ? ink.text : ink.secondary)
                    .padding(.horizontal, NLSpace.sm)
                    .frame(minWidth: 48, minHeight: NLSpace.target)
                    .background { if isEnabled { shape.fill(isOn ? theme.colors.primary : theme.colors.card) } }
                    .overlay { shape.fill(ink.text.opacity(configuration.isPressed ? 0.12 : 0)) }
                    .overlay { if !isOn { shape.strokeBorder(ink.line, lineWidth: 1) } }
                    .contentShape(.rect)
            }
        }
    }
}
