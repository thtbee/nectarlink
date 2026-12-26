// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkDesign
import SwiftUI

struct TouchpadPage: View {
    let pc: PC
    let session: RemoteSession?

    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.accessibilitySwitchControlEnabled) private var switchControl

    var body: some View {
        if voiceOver || switchControl {
            // A pad can't be felt with VoiceOver: buttons for what it does instead.
            RemoteButtons(session: session)
        } else {
            VStack(spacing: NLSpace.sm) {
                Pad(pc: pc, session: session)
                HStack(spacing: NLSpace.xs) {
                    MouseButtons(session: session)
                    DictateButton(session: session)
                }
                DictationLine(pc: pc)
            }
        }
    }
}

struct MouseButtons: View {
    let session: RemoteSession?
    var hasMiddle = true

    var body: some View {
        HStack(spacing: NLSpace.xs) {
            button(String(localized: "remote.left", defaultValue: "Left"), .left)
            if hasMiddle { button(String(localized: "remote.middle", defaultValue: "Middle"), .middle, kind: .outline) }
            button(String(localized: "remote.right", defaultValue: "Right"), .right)
        }
        // Like the buttons of a mouse, in every language.
        .environment(\.layoutDirection, .leftToRight)
        .environment(\.nlSurface, .page)
        // Three words side by side: larger than this they break.
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }

    private func button(_ title: String, _ button: MouseButton, kind: NLButtonKind = .secondary) -> some View {
        NLButton(title, kind: kind, fills: true) { session?.send(.button(button, .click)) }
            .accessibilityIdentifier("remote.button.\(button.rawValue)")
    }
}

/// Everything the pad does, as buttons.
struct RemoteButtons: View {
    let session: RemoteSession?

    var body: some View {
        ScrollView {
            NLTileGrid {
                tile(String(localized: "remote.click", defaultValue: "Click"), .click, .button(.left, .click))
                tile(String(localized: "remote.right_click", defaultValue: "Right-click"), .rightClick, .button(.right, .click))
                tile(String(localized: "remote.scroll_up", defaultValue: "Scroll up"), .arrowUp, .scroll(dx: 0, dy: -3))
                tile(String(localized: "remote.scroll_down", defaultValue: "Scroll down"), .arrowDown, .scroll(dx: 0, dy: 3))
                ForEach(RemoteKey.arrows) { key in tile(key.spoken, key.icon ?? .keyboard, .key(key.id, [])) }
                tile(RemoteKey.enter.spoken, .check, .key(RemoteKey.enter.id, []))
                tile(RemoteKey.escape.spoken, .close, .key(RemoteKey.escape.id, []))
                tile(RemoteKey.tab.spoken, .forward, .key(RemoteKey.tab.id, []))
            }
            .padding(.vertical, NLSpace.xs)
        }
    }

    private func tile(_ title: String, _ icon: NLIcon, _ input: RemoteInput) -> some View {
        NLTile(title, icon: icon, state: session == nil ? .unavailable : .normal) { session?.send(input) }
    }
}
