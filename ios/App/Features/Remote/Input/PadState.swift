// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation

/// A game controller at one moment, in the Xbox layout the PC plugs in
/// (`docs/protocol/remote.md` §3.1). Sticks run -32767 to 32767 with `y` up; triggers 0 to 255.
struct PadState: Equatable, Sendable {
    struct Buttons: OptionSet, Hashable, Sendable {
        let rawValue: UInt16
        static let up = Buttons(rawValue: 0x0001)
        static let down = Buttons(rawValue: 0x0002)
        static let left = Buttons(rawValue: 0x0004)
        static let right = Buttons(rawValue: 0x0008)
        static let start = Buttons(rawValue: 0x0010)
        static let back = Buttons(rawValue: 0x0020)
        static let leftThumb = Buttons(rawValue: 0x0040)
        static let rightThumb = Buttons(rawValue: 0x0080)
        static let leftBumper = Buttons(rawValue: 0x0100)
        static let rightBumper = Buttons(rawValue: 0x0200)
        static let guide = Buttons(rawValue: 0x0400)
        static let a = Buttons(rawValue: 0x1000)
        static let b = Buttons(rawValue: 0x2000)
        static let x = Buttons(rawValue: 0x4000)
        static let y = Buttons(rawValue: 0x8000)
        static let cross: Buttons = [.up, .down, .left, .right]
    }

    struct Stick: Equatable, Sendable {
        var x: Int16 = 0
        var y: Int16 = 0
        var isCentred: Bool { x == 0 && y == 0 }
    }

    var buttons: Buttons = []
    var leftTrigger: UInt8 = 0
    var rightTrigger: UInt8 = 0
    var left = Stick()
    var right = Stick()

    /// What's on the glass together with a controller attached to the iPhone, whose sticks win.
    func merged(with other: PadState) -> PadState {
        PadState(
            buttons: buttons.union(other.buttons), leftTrigger: max(leftTrigger, other.leftTrigger),
            rightTrigger: max(rightTrigger, other.rightTrigger), left: other.left.isCentred ? left : other.left,
            right: other.right.isCentred ? right : other.right
        )
    }

    /// A button or trigger differs, not only a stick: that must reach the PC as it was, so a
    /// quick tap's press and release both do.
    func differsInButtons(from other: PadState) -> Bool {
        buttons != other.buttons || leftTrigger != other.leftTrigger || rightTrigger != other.rightTrigger
    }

    /// Something was pressed that wasn't before.
    func presses(after before: PadState) -> Bool {
        !buttons.subtracting(before.buttons).isEmpty || (leftTrigger > 0 && before.leftTrigger == 0)
            || (rightTrigger > 0 && before.rightTrigger == 0)
    }
}

enum PadMath {
    /// Below this share of its reach a stick is centred.
    static let deadZone = 0.08

    /// A stick pushed `x` right and `y` up, -1 to 1 each. Past the rim it stays on the rim; the
    /// dead zone is taken off and the rest stretched, so a small push still moves a little.
    static func stick(x: Double, y: Double) -> PadState.Stick {
        guard x.isFinite, y.isFinite else { return .init() }
        let reach = hypot(x, y)
        guard reach > deadZone else { return .init() }
        let scaled = (min(reach, 1) - deadZone) / (1 - deadZone) * 32767 / reach
        return .init(x: Int16((x * scaled).rounded()), y: Int16((y * scaled).rounded()))
    }

    /// The d-pad for a thumb `dx`, `dy` from its middle, `y` down. Each direction takes 135
    /// degrees, so the 45 between two of them press both.
    static func cross(dx: Double, dy: Double, deadZone: Double) -> PadState.Buttons {
        guard hypot(dx, dy) >= deadZone else { return [] }
        let angle = atan2(-dy, dx) * 180 / .pi
        var buttons: PadState.Buttons = []
        if angle > -67.5, angle < 67.5 { buttons.insert(.right) }
        if angle > 22.5, angle < 157.5 { buttons.insert(.up) }
        if angle > 112.5 || angle < -112.5 { buttons.insert(.left) }
        if angle > -157.5, angle < -22.5 { buttons.insert(.down) }
        return buttons
    }

    static func trigger(_ value: Double) -> UInt8 {
        guard value.isFinite, value > 0.02 else { return 0 }
        return UInt8((min(value, 1) * 255).rounded())
    }
}

/// Where each control sits on a screen of one size.
struct PadLayout: Equatable, Sendable {
    let size: CGSize
    let stickRadius: Double
    let leftStick: CGPoint
    let rightStick: CGPoint
    let cross: CGPoint
    let crossRadius: Double
    let face: CGPoint
    let faceSpread: Double
    let faceRadius: Double
    let shoulders: [Shoulder: CGRect]
    let small: [PadState.Buttons: CGPoint]
    let smallRadius: Double

    enum Shoulder: String, CaseIterable, Sendable {
        case leftTrigger = "LT", leftBumper = "LB", rightBumper = "RB", rightTrigger = "RT"
    }

    init(_ size: CGSize) {
        self.size = size
        let (w, h) = (size.width, size.height)
        let unit = min(h, w * 0.5)
        stickRadius = unit * 0.15
        leftStick = CGPoint(x: w * 0.15, y: h * 0.55)
        rightStick = CGPoint(x: w * 0.66, y: h * 0.78)
        cross = CGPoint(x: w * 0.34, y: h * 0.78)
        crossRadius = unit * 0.15
        face = CGPoint(x: w * 0.85, y: h * 0.55)
        faceSpread = unit * 0.125
        faceRadius = unit * 0.07
        let margin = 16.0
        let shoulder = CGSize(width: w * 0.14, height: max(unit * 0.13, 44))
        shoulders = [
            .leftTrigger: CGRect(origin: CGPoint(x: margin, y: margin), size: shoulder),
            .leftBumper: CGRect(origin: CGPoint(x: margin * 1.5 + shoulder.width, y: margin), size: shoulder),
            .rightBumper: CGRect(origin: CGPoint(x: w - margin * 1.5 - 2 * shoulder.width, y: margin), size: shoulder),
            .rightTrigger: CGRect(origin: CGPoint(x: w - margin - shoulder.width, y: margin), size: shoulder),
        ]
        small = [
            .back: CGPoint(x: w * 0.40, y: h * 0.40), .guide: CGPoint(x: w * 0.50, y: h * 0.40), .start: CGPoint(x: w * 0.60, y: h * 0.40),
        ]
        smallRadius = max(unit * 0.06, 16)
    }

    /// In the Xbox places: Y up, A down, X left, B right.
    var faces: [(button: PadState.Buttons, name: String, at: CGPoint)] {
        [
            (.y, "Y", CGPoint(x: face.x, y: face.y - faceSpread)), (.a, "A", CGPoint(x: face.x, y: face.y + faceSpread)),
            (.x, "X", CGPoint(x: face.x - faceSpread, y: face.y)), (.b, "B", CGPoint(x: face.x + faceSpread, y: face.y)),
        ]
    }

    fileprivate func isInCross(_ p: CGPoint) -> Bool { distance(p, cross) <= crossRadius * 1.35 }
    fileprivate func isInFaces(_ p: CGPoint) -> Bool { distance(p, face) <= faceSpread + faceRadius * 1.6 }
    fileprivate func nearestFace(_ p: CGPoint) -> PadState.Buttons {
        faces.min { distance(p, $0.at) < distance(p, $1.at) }?.button ?? []
    }
}

private func distance(_ a: CGPoint, _ b: CGPoint) -> Double { hypot(a.x - b.x, a.y - b.y) }

/// The fingers on the drawn controller. Each works on its own, so thumbs on a stick and a button
/// at once work.
struct PadTouches: Sendable {
    /// A stick under a thumb: where it landed, and where it is.
    struct HeldStick: Equatable, Sendable {
        var isLeft: Bool
        var origin: CGPoint
        var at: CGPoint
        var isClicked: Bool
    }

    private enum Touch: Sendable {
        case shoulder(PadLayout.Shoulder)
        case small(PadState.Buttons)
        case face(PadState.Buttons)
        case cross(PadState.Buttons)
        case stick(HeldStick)
    }

    /// A second tap on a stick within this long clicks it while the thumb stays down.
    static let clickTime: TimeInterval = 0.3

    private(set) var layout: PadLayout
    private var touches: [Int: Touch] = [:]
    private var lastStick: [Bool: (time: TimeInterval, at: CGPoint)] = [:]

    init(_ layout: PadLayout) { self.layout = layout }

    var sticks: [HeldStick] {
        touches.values.compactMap { if case let .stick(stick) = $0 { stick } else { nil } }
    }

    mutating func began(_ samples: [TouchSample]) {
        for sample in samples { touches[sample.id] = land(sample.position, at: sample.time) }
    }

    mutating func moved(_ samples: [TouchSample]) {
        for sample in samples {
            let p = sample.position
            switch touches[sample.id] {
            case .stick(var stick):
                stick.at = p
                touches[sample.id] = .stick(stick)
            case .face:
                // Slides from one button to the next.
                touches[sample.id] = .face(layout.isInFaces(p) ? layout.nearestFace(p) : [])
            case .cross:
                touches[sample.id] = .cross(layout.isInCross(p) ? crossAt(p) : [])
            case .shoulder, .small, nil:
                break
            }
        }
    }

    mutating func ended(_ samples: [TouchSample]) {
        for sample in samples {
            if case let .stick(stick)? = touches.removeValue(forKey: sample.id) {
                lastStick[stick.isLeft] = (sample.time, sample.position)
            }
        }
    }

    mutating func letGo() { touches.removeAll() }

    var state: PadState {
        var pad = PadState()
        for touch in touches.values {
            switch touch {
            case .shoulder(.leftTrigger): pad.leftTrigger = 255
            case .shoulder(.rightTrigger): pad.rightTrigger = 255
            case .shoulder(.leftBumper): pad.buttons.insert(.leftBumper)
            case .shoulder(.rightBumper): pad.buttons.insert(.rightBumper)
            case let .small(button), let .face(button), let .cross(button): pad.buttons.formUnion(button)
            case let .stick(stick):
                let push = PadMath.stick(
                    x: (stick.at.x - stick.origin.x) / layout.stickRadius, y: (stick.origin.y - stick.at.y) / layout.stickRadius
                )
                if stick.isLeft { pad.left = push } else { pad.right = push }
                if stick.isClicked { pad.buttons.insert(stick.isLeft ? .leftThumb : .rightThumb) }
            }
        }
        return pad
    }

    private func crossAt(_ p: CGPoint) -> PadState.Buttons {
        PadMath.cross(dx: p.x - layout.cross.x, dy: p.y - layout.cross.y, deadZone: layout.crossRadius * 0.25)
    }

    private func land(_ p: CGPoint, at time: TimeInterval) -> Touch {
        for (shoulder, place) in layout.shoulders where place.insetBy(dx: -4, dy: -4).contains(p) { return .shoulder(shoulder) }
        for (button, place) in layout.small where distance(p, place) <= layout.smallRadius * 1.5 { return .small(button) }
        if layout.isInCross(p) { return .cross(crossAt(p)) }
        if layout.isInFaces(p) { return .face(layout.nearestFace(p)) }
        // Anywhere else on a side moves that side's stick, from where the thumb lands.
        let isLeft = p.x < layout.size.width / 2
        let isClicked = lastStick[isLeft].map { time - $0.time <= Self.clickTime && distance($0.at, p) <= layout.stickRadius } ?? false
        return .stick(HeldStick(isLeft: isLeft, origin: p, at: p, isClicked: isClicked))
    }
}
