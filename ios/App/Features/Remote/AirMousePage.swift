// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreMotion
import NectarlinkDesign
import Observation
import SwiftUI

/// Aims the PC's pointer with the iPhone's gyroscope while the pad is held, or while it's kept on.
@MainActor
@Observable
final class AirMouse {
    /// Aims without a finger on the pad.
    var staysOn = false { didSet { update() } }
    private(set) var isAiming = false
    /// Where the dot on the pad is, away from its middle, in points.
    private(set) var offset = CGSize.zero

    @ObservationIgnored var sensitivity = 1.0
    @ObservationIgnored var send: @MainActor (RemoteInput) -> Void = { _ in }
    @ObservationIgnored private let motion = CMMotionManager()
    @ObservationIgnored private var fingers = AirPadTracker()
    @ObservationIgnored private var filter = AirMouseFilter()

    var isAvailable: Bool { motion.isDeviceMotionAvailable }

    func touched(_ phase: TouchGlass.Phase, _ touches: [TouchSample]) {
        let outputs: [AirPadTracker.Output]
        switch phase {
        case .began:
            fingers.began(touches)
            outputs = []
        case .moved: outputs = fingers.moved(touches)
        case .ended: outputs = fingers.ended(touches.map(\.id), at: touches.map(\.time).max() ?? 0)
        case .cancelled:
            fingers.cancelled()
            outputs = []
        }
        update()
        for output in outputs {
            switch output {
            case let .click(button): send(.button(button, .click))
            case let .scroll(dx, dy): send(.scroll(dx: dx, dy: dy))
            }
        }
    }

    /// The screen goes, or the app: a phone in a pocket never moves the PC's pointer.
    func stop() {
        fingers.cancelled()
        staysOn = false
        update()
    }

    private func update() {
        let aims = isAvailable && !fingers.isPaused && (fingers.isHeld || staysOn)
        guard aims != isAiming else { return }
        isAiming = aims
        filter.reset()
        offset = .zero
        guard aims else {
            motion.stopDeviceMotionUpdates()
            return
        }
        motion.deviceMotionUpdateInterval = 1.0 / 100
        motion.startDeviceMotionUpdates(to: .main) { [weak self] reading, _ in
            guard let reading else { return }
            let (turn, time) = (reading.rotationRate, reading.timestamp)
            MainActor.assumeIsolated { self?.turned(turn.x, turn.y, turn.z, at: time) }
        }
    }

    private func turned(_ x: Double, _ y: Double, _ z: Double, at time: TimeInterval) {
        guard isAiming else { return }
        let step = filter.step(x: x, y: y, z: z, at: time, sensitivity: sensitivity)
        guard abs(step.dx) >= 0.05 || abs(step.dy) >= 0.05 else { return }
        send(.move(dx: step.dx, dy: step.dy))
        offset.width = min(max(offset.width + step.dx * 0.14, -48), 48)
        offset.height = min(max(offset.height + step.dy * 0.14, -48), 48)
    }
}

struct AirMousePage: View {
    let pc: PC
    let session: RemoteSession?

    @AppStorage(RemoteSettings.speedKey) private var speed = RemoteSettings.speedDefault
    @Environment(\.nlTheme) private var theme
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.scenePhase) private var phase
    @State private var air = AirMouse()

    var body: some View {
        VStack(spacing: NLSpace.sm) {
            if !air.isAvailable {
                NLNotice(String(localized: "remote.air_none", defaultValue: "This iPhone can't tell how it's turned right now. Use the touchpad instead."), kind: .warning)
            }
            HStack(spacing: NLSpace.xs) {
                pad
                ScrollStripView { session?.send(.scroll(dx: 0, dy: $0)) }.frame(width: 36)
            }
            .environment(\.layoutDirection, .leftToRight)
            .defersSystemGestures(on: .all)
            VStack(spacing: 0) {
                NLToggleRow(
                    String(localized: "remote.air_keep", defaultValue: "Keep aiming"),
                    subtitle: String(localized: "remote.air_keep_why", defaultValue: "Moves the pointer without holding the pad"),
                    isOn: Binding(get: { air.staysOn }, set: { air.staysOn = $0 })
                )
                .accessibilityIdentifier("remote.air_keep")
            }
            .nlCardBackground()
            .disabled(!air.isAvailable)
            HStack(spacing: NLSpace.xs) {
                MouseButtons(session: session, hasMiddle: false)
                DictateButton(session: session)
            }
            DictationLine(pc: pc)
        }
        .keepsScreenOn(session != nil && air.isAiming)
        .onAppear { connect() }
        .onChange(of: session.map(ObjectIdentifier.init)) { connect() }
        .onChange(of: speed, initial: true) { air.sensitivity = speed }
        .onChange(of: phase) { if phase != .active { air.stop() } }
        .onDisappear { air.stop() }
    }

    private func connect() {
        if session == nil { air.stop() }
        air.send = { [weak session = self.session] in session?.send($0) }
    }

    private var pad: some View {
        let ink = theme.ink(.card)
        let shape = RoundedRectangle(cornerRadius: theme.shape.card, style: .continuous)
        return ZStack {
            if isEnabled { shape.fill(air.isAiming ? theme.colors.tile : theme.colors.card) }
            Circle().strokeBorder(ink.line, lineWidth: 1).frame(width: 96, height: 96)
            Circle()
                .fill(isEnabled ? theme.colors.primary : ink.line)
                .frame(width: air.isAiming ? 20 : 12, height: air.isAiming ? 20 : 12)
                .offset(air.offset)
            VStack {
                NLText(
                    air.isAiming
                        ? String(localized: "remote.air_aiming", defaultValue: "Turn your iPhone to aim")
                        : String(localized: "remote.air_hold", defaultValue: "Hold to aim"),
                    .callout
                )
                Spacer()
                NLText(String(localized: "remote.air_hint", defaultValue: "Tap to click. Two fingers scroll or right-click."), .footnote)
                    .foregroundStyle(ink.secondary)
            }
            .multilineTextAlignment(.center)
            .foregroundStyle(isEnabled ? ink.text : ink.secondary)
            .padding(NLSpace.md)
            TouchGlass { air.touched($0, $1) }
            shape.strokeBorder(air.isAiming ? theme.colors.primary : isEnabled ? ink.outline : ink.line, lineWidth: air.isAiming ? 2 : 1)
                .allowsHitTesting(false)
        }
        .clipShape(shape)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(RemoteScreen.Mode.air.title)
        .accessibilityIdentifier("remote.air_pad")
        .accessibilityDirectTouch(isEnabled)
    }
}
