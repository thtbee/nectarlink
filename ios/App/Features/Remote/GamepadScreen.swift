// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import GameController
import NectarlinkCore
import NectarlinkDesign
import Observation
import SwiftUI
import UIKit

/// The iPhone as one PC's game controller: what's touched on the glass, together with a
/// controller attached to the iPhone. The PC sees one Xbox controller.
@MainActor
@Observable
final class Gamepad {
    enum Plug: Equatable {
        case plugging
        case plugged
        case denied
        /// Windows needs a driver to make a controller.
        case needsDriver
        case failed
        case offline
    }

    private(set) var plug = Plug.plugging
    /// What the drawn controller shows.
    private(set) var shown = PadState()
    private(set) var sticks: [PadTouches.HeldStick] = []
    /// The controller attached to the iPhone, by its name.
    private(set) var attached: String?
    var hidesControls = false {
        didSet { if hidesControls { letGoOfGlass() } }
    }

    /// The drawn controls make room once an attached controller is used.
    @ObservationIgnored var hidesByItself = false
    @ObservationIgnored private var hidByItself = false
    @ObservationIgnored private var shownAgainAt: Date?
    @ObservationIgnored private var touches: PadTouches?
    @ObservationIgnored private var glass = PadState()
    @ObservationIgnored private var real = PadState()
    @ObservationIgnored private var session: RemoteSession?
    @ObservationIgnored private let click = UIImpactFeedbackGenerator(style: .rigid)

    // MARK: The PC's side

    /// Plugs a controller in at the PC and keeps it there, until cancelled. Asks again while the
    /// PC doesn't allow it yet.
    func run(_ node: NectarlinkNode, pc: String) async {
        plug = .plugging
        let session = RemoteSession(pcID: pc, node: node)
        self.session = session
        defer {
            // Another run may have taken over by now: its controller stays plugged in.
            if self.session === session {
                session.send(.padOff)
                self.session = nil
            }
        }
        repeat {
            do {
                try await node.send(state, to: pc, reliable: true)
                plug = .plugged
            } catch {
                guard !Task.isCancelled else { return }
                plug = switch error {
                case NectarlinkError.Denied: .denied
                case NectarlinkError.Unsupported: .needsDriver
                case NectarlinkError.Internal: .failed
                default: .offline
                }
            }
            guard plug == .denied else { break }
            guard (try? await Task.sleep(for: .milliseconds(1500))) != nil else { return }
        } while !Task.isCancelled
        guard plug == .plugged else { return }
        // The newest again every 100 ms: a lost one is made up for, and the PC lets go of
        // everything once the iPhone goes quiet.
        while !Task.isCancelled {
            session.send(.pad(state, isUpdate: true))
            guard (try? await Task.sleep(for: .milliseconds(100))) != nil else { return }
        }
    }

    func wentOffline() { plug = .offline }

    private var state: PadState { glass.merged(with: real) }

    private func changed(from before: PadState) {
        let now = state
        guard now != before else { return }
        shown = now
        if plug == .plugged { session?.send(.pad(now, isUpdate: !now.differsInButtons(from: before))) }
    }

    // MARK: The glass

    func layOut(_ layout: PadLayout) {
        guard touches?.layout != layout else { return }
        // Fingers from before the screen changed hold nothing.
        letGoOfGlass()
        touches = PadTouches(layout)
    }

    func touched(_ phase: TouchGlass.Phase, _ samples: [TouchSample]) {
        guard touches != nil else { return }
        let before = state
        let pressedBefore = glass
        switch phase {
        case .began:
            click.prepare()
            touches?.began(samples)
        case .moved: touches?.moved(samples)
        case .ended: touches?.ended(samples)
        case .cancelled: touches?.letGo()
        }
        sticks = touches?.sticks ?? []
        glass = touches?.state ?? PadState()
        if glass.presses(after: pressedBefore) { click.impactOccurred() }
        changed(from: before)
    }

    private func letGoOfGlass() {
        let before = state
        touches?.letGo()
        sticks = []
        glass = PadState()
        changed(from: before)
    }

    // MARK: An attached controller

    /// Takes the controller in use now, or none. Called when one comes, goes or is picked up.
    func adoptController() {
        let controller = GCController.current ?? GCController.controllers().first
        for other in GCController.controllers() where other !== controller { other.extendedGamepad?.valueChangedHandler = nil }
        guard let controller, let pad = controller.extendedGamepad else {
            attached = nil
            took(PadState())
            if hidByItself {
                hidByItself = false
                hidesControls = false
            }
            return
        }
        attached = controller.vendorName ?? String(localized: "gamepad.attached", defaultValue: "Controller")
        controller.handlerQueue = .main
        // Its buttons are the PC's here, not iOS's.
        Self.setSystemGestures(of: pad, .disabled)
        pad.valueChangedHandler = { [weak self] pad, _ in
            let state = PadState(pad)
            MainActor.assumeIsolated { self?.pressed(state) }
        }
        took(PadState(pad))
    }

    /// Something was done on the attached controller: the drawn one may make room for the game.
    private func pressed(_ state: PadState) {
        took(state)
        let rests = shownAgainAt.map { Date.now.timeIntervalSince($0) < 3 } ?? false
        guard state != PadState(), hidesByItself, !hidesControls, !rests else { return }
        hidByItself = true
        hidesControls = true
    }

    /// The screen goes: the controller is iOS's again.
    func letGoOfController() {
        for pad in GCController.controllers().compactMap(\.extendedGamepad) {
            pad.valueChangedHandler = nil
            Self.setSystemGestures(of: pad, .enabled)
        }
    }

    private static func setSystemGestures(of pad: GCExtendedGamepad, _ state: GCControllerElement.SystemGestureState) {
        for button in [pad.buttonHome, pad.buttonOptions, pad.buttonMenu] { button?.preferredSystemGestureState = state }
    }

    private func took(_ new: PadState) {
        let before = state
        real = new
        changed(from: before)
    }

    func showControls() {
        hidByItself = false
        shownAgainAt = .now
        hidesControls = false
    }
}

extension PadState {
    /// What an attached controller is doing.
    init(_ pad: GCExtendedGamepad) {
        self.init()
        let pressed: [(GCControllerButtonInput?, Buttons)] = [
            (pad.buttonA, .a), (pad.buttonB, .b), (pad.buttonX, .x), (pad.buttonY, .y), (pad.leftShoulder, .leftBumper),
            (pad.rightShoulder, .rightBumper), (pad.leftThumbstickButton, .leftThumb), (pad.rightThumbstickButton, .rightThumb),
            (pad.buttonMenu, .start), (pad.buttonOptions, .back), (pad.buttonHome, .guide), (pad.dpad.up, .up), (pad.dpad.down, .down),
            (pad.dpad.left, .left), (pad.dpad.right, .right),
        ]
        for (button, bit) in pressed where button?.isPressed == true { buttons.insert(bit) }
        leftTrigger = PadMath.trigger(Double(pad.leftTrigger.value))
        rightTrigger = PadMath.trigger(Double(pad.rightTrigger.value))
        left = PadMath.stick(x: Double(pad.leftThumbstick.xAxis.value), y: Double(pad.leftThumbstick.yAxis.value))
        right = PadMath.stick(x: Double(pad.rightThumbstick.xAxis.value), y: Double(pad.rightThumbstick.yAxis.value))
    }
}

struct GamepadScreen: View {
    let pcID: String

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nlTheme) private var theme
    @Environment(\.scenePhase) private var phase
    @AppStorage("gamepad.hides_by_itself") private var hidesByItself = false
    @State private var pad = Gamepad()
    @State private var round = 0

    private struct Key: Hashable {
        var isConnected: Bool
        var isActive: Bool
        var core: ObjectIdentifier?
        var round: Int
    }

    var body: some View {
        let pc = model.pc(pcID)
        let name = pc?.name ?? ""
        ZStack(alignment: .top) {
            (pad.hidesControls ? Color.black : theme.colors.page).ignoresSafeArea()
            if !pad.hidesControls {
                GeometryReader { space in
                    let layout = PadLayout(space.size)
                    PadDrawing(layout: layout, pad: pad.shown, sticks: pad.sticks)
                        .overlay { TouchGlass { pad.touched($0, $1) } }
                        .onChange(of: layout, initial: true) { pad.layOut(layout) }
                        .accessibilityElement()
                        .accessibilityLabel(String(localized: "gamepad.for", defaultValue: "Gamepad for \(name)"))
                        .accessibilityDirectTouch()
                        .accessibilityIdentifier("gamepad.pad")
                }
                .transition(.opacity)
                top
            } else {
                Button { pad.showControls() } label: {
                    Capsule().fill(.white.opacity(0.45)).frame(width: 36, height: 5)
                        .frame(width: 96, height: NLSpace.target)
                        .contentShape(.rect)
                }
                .accessibilityLabel(String(localized: "gamepad.show", defaultValue: "Show the controls"))
                .accessibilityIdentifier("gamepad.show")
            }
            if pad.plug != .plugged { status(pc) }
        }
        .nlAnimation(.fade, value: pad.hidesControls)
        .environment(\.layoutDirection, .leftToRight)
        .persistentSystemOverlays(.hidden)
        .defersSystemGestures(on: .all)
        .statusBarHidden()
        .keepsScreenOn(pc?.isConnected == true)
        .onAppear { ScreenTurning.lieDown() }
        .onDisappear { ScreenTurning.allow(.portrait) }
        .task(id: Key(isConnected: pc?.isConnected == true, isActive: phase == .active, core: model.node.map(ObjectIdentifier.init), round: round)) {
            // Only while it's on screen: after leaving the app the PC's controller is unplugged.
            guard phase == .active else { return }
            guard pc?.isConnected == true, let node = model.node else { return pad.wentOffline() }
            await pad.run(node, pc: pcID)
        }
        .onChange(of: hidesByItself, initial: true) { pad.hidesByItself = hidesByItself }
        .onAppear { pad.adoptController() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidConnect)) { _ in pad.adoptController() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidDisconnect)) { _ in pad.adoptController() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidBecomeCurrent)) { _ in pad.adoptController() }
        .onDisappear { pad.letGoOfController() }
    }

    private var top: some View {
        VStack(spacing: NLSpace.xs) {
            HStack(spacing: NLSpace.xs) {
                NLIconButton(.conceal, label: String(localized: "gamepad.hide", defaultValue: "Hide the controls"), kind: .secondary) { pad.hidesControls = true }
                    .accessibilityIdentifier("gamepad.hide")
                NLIconButton(.close, label: String(localized: "gamepad.close", defaultValue: "Close"), kind: .secondary) { dismiss() }
                    .accessibilityIdentifier("gamepad.close")
            }
            if let name = pad.attached {
                HStack(spacing: NLSpace.xs) {
                    NLBadge(name)
                    ChoiceChip(String(localized: "gamepad.auto_hide", defaultValue: "Hide by itself"), isChosen: hidesByItself) { hidesByItself.toggle() }
                }
                .dynamicTypeSize(...DynamicTypeSize.xLarge)
            }
        }
        .padding(.top, NLSpace.xs)
    }

    private func status(_ pc: PC?) -> some View {
        let name = pc?.name ?? ""
        let (title, text): (String, String?) = switch pad.plug {
        case .plugging, .plugged: (String(localized: "gamepad.plugging", defaultValue: "Plugging a controller into \(name)."), nil)
        case .denied: (
            String(localized: "remote.denied_title", defaultValue: "Allow this iPhone on \(name)"),
            String(localized: "remote.denied", defaultValue: "It's asking now. You can also allow it there in NectarLink's Settings, under Control.")
        )
        case .needsDriver: (
            String(localized: "gamepad.driver", defaultValue: "\(name) needs a controller driver"),
            String(localized: "gamepad.driver_how", defaultValue: "Install ViGEmBus on it, then try again. Games there will see an Xbox controller.")
        )
        case .failed: (String(localized: "gamepad.failed", defaultValue: "No controller could be plugged into \(name)."), nil)
        case .offline: (String(localized: "pc.offline", defaultValue: "\(name) is offline."), nil)
        }
        return NLCard {
            HStack(spacing: NLSpace.sm) {
                if pad.plug == .plugging { NLSpinner() }
                NLText(title, .headline)
            }
            if let text { NLText(text, .callout) }
            HStack(spacing: NLSpace.xs) {
                if pad.plug != .plugging, pad.plug != .denied {
                    NLButton(String(localized: "pc.try_again", defaultValue: "Try again"), size: .compact) { round += 1 }
                }
                NLButton(String(localized: "gamepad.close", defaultValue: "Close"), kind: .secondary, size: .compact) { dismiss() }
                    .accessibilityIdentifier("gamepad.status_close")
            }
        }
        .frame(maxWidth: 420)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("gamepad.status")
    }
}

/// The controller as it's drawn: each control where the finger finds it, lit while it's pressed.
private struct PadDrawing: View {
    let layout: PadLayout
    let pad: PadState
    let sticks: [PadTouches.HeldStick]
    @Environment(\.nlTheme) private var theme

    var body: some View {
        // Drawn off the main actor: it gets what it needs, not the view.
        let (layout, pad, sticks, colors, ink) = (self.layout, self.pad, self.sticks, theme.colors, theme.ink(.card))
        Canvas { context, _ in
            func fill(_ path: Path, _ isDown: Bool) {
                context.fill(path, with: .color(isDown ? colors.primary : colors.card))
                context.stroke(path, with: .color(ink.line), lineWidth: 1)
            }
            func text(_ text: String, _ at: CGPoint, _ isDown: Bool, _ size: Double) {
                context.draw(
                    Text(verbatim: text).font(.system(size: size, weight: .semibold)).foregroundStyle(isDown ? colors.onPrimary : ink.text), at: at
                )
            }
            func round(_ at: CGPoint, _ radius: Double) -> Path {
                Path(ellipseIn: CGRect(x: at.x - radius, y: at.y - radius, width: 2 * radius, height: 2 * radius))
            }

            for (shoulder, place) in layout.shoulders {
                let isDown = switch shoulder {
                case .leftTrigger: pad.leftTrigger > 0
                case .rightTrigger: pad.rightTrigger > 0
                case .leftBumper: pad.buttons.contains(.leftBumper)
                case .rightBumper: pad.buttons.contains(.rightBumper)
                }
                fill(Path(roundedRect: place, cornerRadius: place.height / 2), isDown)
                text(shoulder.rawValue, CGPoint(x: place.midX, y: place.midY), isDown, 14)
            }
            for (button, place) in layout.small {
                let isDown = pad.buttons.contains(button)
                fill(round(place, layout.smallRadius), isDown)
                let symbol = button == .start ? "line.3.horizontal" : button == .back ? "square.on.square" : "circle.fill"
                context.draw(
                    Text(Image(systemName: symbol)).font(.system(size: layout.smallRadius * 0.8, weight: .semibold))
                        .foregroundStyle(isDown ? colors.onPrimary : button == .guide ? colors.primary : ink.text),
                    at: place
                )
            }
            for face in layout.faces {
                let isDown = pad.buttons.contains(face.button)
                fill(round(face.at, layout.faceRadius), isDown)
                text(face.name, face.at, isDown, 18)
            }

            let (middle, arm) = (layout.cross, layout.crossRadius)
            let thick = arm * 0.62
            let arms: [(PadState.Buttons, CGRect)] = [
                (.up, CGRect(x: middle.x - thick / 2, y: middle.y - arm, width: thick, height: arm - thick / 2)),
                (.down, CGRect(x: middle.x - thick / 2, y: middle.y + thick / 2, width: thick, height: arm - thick / 2)),
                (.left, CGRect(x: middle.x - arm, y: middle.y - thick / 2, width: arm - thick / 2, height: thick)),
                (.right, CGRect(x: middle.x + thick / 2, y: middle.y - thick / 2, width: arm - thick / 2, height: thick)),
            ]
            context.fill(Path(CGRect(x: middle.x - thick / 2, y: middle.y - thick / 2, width: thick, height: thick)), with: .color(colors.card))
            for (button, place) in arms { fill(Path(roundedRect: place, cornerRadius: thick * 0.2), pad.buttons.contains(button)) }

            for (isLeft, home) in [(true, layout.leftStick), (false, layout.rightStick)] {
                let held = sticks.first { $0.isLeft == isLeft }
                let base = held?.origin ?? home
                let push = isLeft ? pad.left : pad.right
                fill(round(base, layout.stickRadius), false)
                let reach = layout.stickRadius * 0.6 / 32767
                let knob = CGPoint(x: base.x + Double(push.x) * reach, y: base.y - Double(push.y) * reach)
                fill(round(knob, layout.stickRadius * 0.45), held != nil || pad.buttons.contains(isLeft ? .leftThumb : .rightThumb))
            }
        }
    }
}
