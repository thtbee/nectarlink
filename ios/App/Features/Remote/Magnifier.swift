// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkDesign
import SwiftUI

/// The PC's screen magnifier, small at the pad's corner: zoom out, back to normal, zoom in. The
/// PC follows the pointer while it's zoomed, so moving on the pad pans.
struct Magnifier: View {
    let session: RemoteSession?
    @Environment(\.nlTheme) private var theme

    var body: some View {
        let shape = Capsule()
        Group {
            if session?.cannotZoom == true {
                NLText(String(localized: "remote.zoom_none", defaultValue: "This PC can't zoom right now"), .footnote)
                    .padding(.horizontal, NLSpace.sm)
                    .frame(minHeight: NLSpace.target)
            } else {
                HStack(spacing: 0) {
                    button(.zoomOut, String(localized: "deck.zoom_out", defaultValue: "Zoom out"), .out)
                    button(.zoomOff, String(localized: "deck.zoom_off", defaultValue: "Magnifier off"), .off)
                    button(.zoomIn, String(localized: "deck.zoom_in", defaultValue: "Zoom in"), .in)
                }
            }
        }
        .foregroundStyle(theme.ink(.card).secondary)
        .background(theme.colors.card, in: shape)
        .overlay { shape.strokeBorder(theme.ink(.card).line, lineWidth: 1).allowsHitTesting(false) }
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    private func button(_ icon: NLIcon, _ label: String, _ step: MagnifyStep) -> some View {
        NLIconButton(icon, label: label) { session?.send(.magnify(step)) }
            .buttonRepeatBehavior(step == .off ? .disabled : .enabled)
            .accessibilityIdentifier("remote.zoom.\(step.rawValue)")
    }
}
