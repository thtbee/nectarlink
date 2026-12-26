// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import SwiftUI
import UIKit

/// Every finger on an area, as samples: for controls that several fingers use at once.
struct TouchGlass: UIViewRepresentable {
    enum Phase { case began, moved, ended, cancelled }

    let touched: @MainActor (Phase, [TouchSample]) -> Void

    func makeUIView(context: Context) -> TouchGlassView { TouchGlassView() }
    func updateUIView(_ view: TouchGlassView, context: Context) { view.touched = touched }
    static func dismantleUIView(_ view: TouchGlassView, coordinator: ()) { view.touched(.cancelled, []) }
}

final class TouchGlassView: UIView {
    var touched: @MainActor (TouchGlass.Phase, [TouchSample]) -> Void = { _, _ in }

    init() {
        super.init(frame: .zero)
        isMultipleTouchEnabled = true
        backgroundColor = .clear
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) { tell(.began, touches) }
    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) { tell(.moved, touches) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) { tell(.ended, touches) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { touched(.cancelled, []) }

    private func tell(_ phase: TouchGlass.Phase, _ touches: Set<UITouch>) {
        touched(phase, touches.map {
            TouchSample(id: ObjectIdentifier($0).hashValue, position: $0.location(in: self), time: $0.timestamp)
        })
    }
}
