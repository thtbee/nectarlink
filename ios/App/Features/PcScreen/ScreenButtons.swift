// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// Picks the buttons and their order.
struct ScreenButtonsSheet: View {
    let pc: PC
    @Binding var setup: ScreenSetup
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let shown = setup.buttons
        let tiles = pc.deck?.pages.flatMap(\.tiles) ?? []
        NavigationStack {
            List {
                Section {
                    ForEach(shown, id: \.self) { button in line(button, tiles).nlListRow() }
                        .onMove { setup.buttons.move(fromOffsets: $0, toOffset: $1) }
                        .onDelete { setup.buttons.remove(atOffsets: $0) }
                } header: {
                    NLSectionTitle(String(localized: "screen.buttons_shown", defaultValue: "Shown, in this order")).listRowInsets(.horizontal, 0)
                }
                let others = ScreenButton.ready.filter { !shown.contains($0) } + tiles.map { .deck($0.id) }.filter { !shown.contains($0) }
                if !others.isEmpty {
                    Section {
                        ForEach(others, id: \.self) { button in
                            Button { setup.buttons.append(button) } label: {
                                HStack {
                                    line(button, tiles)
                                    Spacer()
                                    NLIconView(.add, .small)
                                }
                                .contentShape(.rect)
                            }
                            .buttonStyle(.plain)
                            .nlListRow()
                        }
                    } header: {
                        NLSectionTitle(String(localized: "screen.buttons_more", defaultValue: "More")).listRowInsets(.horizontal, 0)
                    }
                }
                Section {
                    Toggle(isOn: $setup.hasTouchpad) {
                        NLText(String(localized: "screen.touchpad", defaultValue: "Touchpad under the picture"), .body)
                    }
                    .nlToggle()
                }
                .nlListRow()
            }
            .environment(\.editMode, .constant(.active))
            .nlList()
            .nlTitle(String(localized: "screen.buttons", defaultValue: "Choose the buttons"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(role: .close) { dismiss() }.accessibilityIdentifier("screen.buttons_done")
                }
            }
        }
    }

    private func line(_ button: ScreenButton, _ tiles: [DeckTile]) -> some View {
        let tile = tiles.first { button == .deck($0.id) }
        return HStack(spacing: NLSpace.sm) {
            NLIconView(tile?.shownIcon(pc.deckState) ?? button.icon).frame(width: 28)
            NLText(tile?.shownLabel ?? button.title, .body, isName: tile != nil)
        }
    }
}
