// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import SwiftUI
import UIKit

/// The touchpad's glass: fingers in, input for the PC out. It draws the mark under the finger
/// itself, so nothing in SwiftUI is worked out again while a finger moves.
struct TouchpadSurface: UIViewRepresentable {
    var sensitivity: Double
    var gestures: Bool
    var markColor: Color
    var send: @MainActor ([RemoteInput]) -> Void
    var onDragging: @MainActor (Bool) -> Void = { _ in }

    func makeUIView(context: Context) -> TouchpadUIView {
        TouchpadUIView()
    }

    func updateUIView(_ view: TouchpadUIView, context: Context) {
        view.tracker.sensitivity = sensitivity
        view.tracker.gestures = gestures
        view.markColor = UIColor(markColor)
        view.send = send
        view.onDragging = onDragging
    }

    static func dismantleUIView(_ view: TouchpadUIView, coordinator: ()) {
        view.letGo()
    }
}

final class TouchpadUIView: UIView {
    var tracker = TouchpadTracker()
    var send: @MainActor ([RemoteInput]) -> Void = { _ in }
    var onDragging: @MainActor (Bool) -> Void = { _ in }
    var markColor: UIColor = .tintColor {
        didSet {
            halo.backgroundColor = markColor.withAlphaComponent(0.22).cgColor
            dot.backgroundColor = markColor.withAlphaComponent(0.65).cgColor
        }
    }

    private let halo = CALayer()
    private let dot = CALayer()
    private let click = UIImpactFeedbackGenerator(style: .light)
    private let hold = UIImpactFeedbackGenerator(style: .medium)

    init() {
        super.init(frame: .zero)
        isMultipleTouchEnabled = true
        backgroundColor = .clear
        for (layer, size) in [(halo, 56.0), (dot, 12.0)] {
            layer.bounds = CGRect(x: 0, y: 0, width: size, height: size)
            layer.cornerRadius = size / 2
            layer.isHidden = true
            self.layer.addSublayer(layer)
        }
        // Each touch alone goes to whoever reads the screen; the page has buttons for them.
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    /// Three fingers here are for the PC, not for the iPhone's undo and paste.
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        if tracker.fingerCount == 0 { click.prepare() }
        handle(tracker.began(samples(touches)))
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        handle(tracker.moved(samples(touches)))
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        handle(tracker.ended(touches.map(id), at: touches.map(\.timestamp).max() ?? 0))
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        letGo()
    }

    override func willMove(toWindow window: UIWindow?) {
        super.willMove(toWindow: window)
        if window == nil { letGo() }
    }

    /// Lets go of whatever is held on the PC.
    func letGo() {
        handle(tracker.cancelled())
    }

    private var wasDragging = false

    private func handle(_ outputs: [TouchpadTracker.Output]) {
        showMark()
        if tracker.isDragging != wasDragging {
            wasDragging = tracker.isDragging
            if wasDragging { hold.impactOccurred() }
            onDragging(wasDragging)
        }
        guard !outputs.isEmpty else { return }
        send(outputs.map { output in
            switch output {
            case let .move(dx, dy): return .move(dx: dx, dy: dy)
            case let .scroll(dx, dy): return .scroll(dx: dx, dy: dy)
            case let .gesture(gesture): return .gesture(gesture)
            case let .button(button, action):
                if action == .click { click.impactOccurred() }
                return .button(button, action)
            }
        })
    }

    private func showMark() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for layer in [halo, dot] {
            layer.isHidden = tracker.touchPoint == nil
            if let point = tracker.touchPoint { layer.position = point }
        }
        CATransaction.commit()
    }

    private func id(_ touch: UITouch) -> Int { ObjectIdentifier(touch).hashValue }

    private func samples(_ touches: Set<UITouch>) -> [TouchSample] {
        touches.map { TouchSample(id: id($0), position: $0.location(in: self), time: $0.timestamp) }
    }
}
