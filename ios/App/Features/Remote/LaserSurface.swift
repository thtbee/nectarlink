// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreMotion
import Observation
import SwiftUI
import UIKit

/// The laser pointer while it's held: under the finger, then led by the iPhone's tilt or the finger.
@MainActor
@Observable
final class LaserPointer {
    private(set) var isOn = false
    private(set) var aim = LaserAim()

    @ObservationIgnored private var send: @MainActor (RemoteInput) -> Void = { _ in }
    @ObservationIgnored private let motion = CMMotionManager()
    @ObservationIgnored private var repeating: Task<Void, Never>?

    func press(x: Double, y: Double, send: @escaping @MainActor (RemoteInput) -> Void) {
        self.send = send
        aim.press(x: x, y: y)
        isOn = true
        show()
        followTilt()
        repeating?.cancel()
        // Said again every second even if it hasn't moved: the PC hides a dot that stops hearing
        // from its phone.
        repeating = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled, let self else { return }
                show()
            }
        }
    }

    func drag(x: Double, y: Double) {
        guard isOn else { return }
        aim.drag(x: x, y: y)
        show()
    }

    func lift() {
        guard isOn else { return }
        isOn = false
        repeating?.cancel()
        repeating = nil
        motion.stopDeviceMotionUpdates()
        send(.laserOff)
    }

    private func show() { send(.laser(x: aim.x, y: aim.y)) }

    private func followTilt() {
        guard motion.isDeviceMotionAvailable else { return }
        motion.deviceMotionUpdateInterval = 1.0 / 60
        motion.startDeviceMotionUpdates(to: .main) { [weak self] motion, _ in
            guard let attitude = motion?.attitude else { return }
            // Core Motion counts a turn to the left and a tilt up as positive.
            let (yaw, pitch) = (-attitude.yaw, -attitude.pitch)
            MainActor.assumeIsolated {
                guard let self, self.isOn, self.aim.tilt(yaw: yaw, pitch: pitch) else { return }
                self.show()
            }
        }
    }
}

/// The pad that holds the laser: down is on, lifted is off.
struct LaserSurface: UIViewRepresentable {
    var press: @MainActor (_ x: Double, _ y: Double) -> Void
    var drag: @MainActor (_ x: Double, _ y: Double) -> Void
    var lift: @MainActor () -> Void

    func makeUIView(context: Context) -> LaserUIView { LaserUIView() }

    func updateUIView(_ view: LaserUIView, context: Context) {
        view.press = press
        view.drag = drag
        view.lift = lift
    }

    static func dismantleUIView(_ view: LaserUIView, coordinator: ()) { view.letGo() }
}

final class LaserUIView: UIView {
    var press: @MainActor (Double, Double) -> Void = { _, _ in }
    var drag: @MainActor (Double, Double) -> Void = { _, _ in }
    var lift: @MainActor () -> Void = {}

    private var finger: UITouch?
    private var landed = CGPoint.zero
    private var isDragging = false

    init() {
        super.init(frame: .zero)
        backgroundColor = .clear
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard finger == nil, let touch = touches.first else { return }
        finger = touch
        landed = touch.location(in: self)
        isDragging = false
        press(fraction(landed.x, bounds.width), fraction(landed.y, bounds.height))
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let finger, touches.contains(finger) else { return }
        let point = finger.location(in: self)
        // A finger that only rests on the glass leaves the lead to the tilt.
        if !isDragging, hypot(point.x - landed.x, point.y - landed.y) <= TouchpadTracker.tapSlop { return }
        isDragging = true
        drag(fraction(point.x, bounds.width), fraction(point.y, bounds.height))
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        if let finger, touches.contains(finger) { letGo() }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { letGo() }

    override func willMove(toWindow window: UIWindow?) {
        super.willMove(toWindow: window)
        if window == nil { letGo() }
    }

    func letGo() {
        guard finger != nil else { return }
        finger = nil
        lift()
    }

    private func fraction(_ value: Double, _ whole: Double) -> Double { value / max(whole, 1) }
}
