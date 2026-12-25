// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// Where the laser's dot is while it's held, in fractions of the PC's screen. It starts under
/// the finger and follows the phone's tilt from there; once the finger drags it, the finger
/// leads and the tilt is left out, so the two never pull it apart.
struct LaserAim: Equatable, Sendable {
    private(set) var x = 0.5
    private(set) var y = 0.5
    private var fingerLeads = false
    /// The tilt that stands for where the finger landed; nil until the sensor's first word.
    private var zero: (yaw: Double, pitch: Double)?
    private var landedX = 0.5
    private var landedY = 0.5

    /// About 35 degrees sweeps the whole screen.
    private static let yawForWidth = 0.65
    private static let pitchForHeight = 0.50

    mutating func press(x: Double, y: Double) {
        self.x = Self.inside(x)
        self.y = Self.inside(y)
        landedX = self.x
        landedY = self.y
        fingerLeads = false
        zero = nil
    }

    mutating func drag(x: Double, y: Double) {
        fingerLeads = true
        self.x = Self.inside(x)
        self.y = Self.inside(y)
    }

    /// The phone's turn to the right and its tilt down, in radians; true when the dot moved.
    mutating func tilt(yaw: Double, pitch: Double) -> Bool {
        guard !fingerLeads, yaw.isFinite, pitch.isFinite else { return false }
        guard let zero else {
            self.zero = (yaw, pitch)
            return false
        }
        // The short way round, also across the angle where the sensor starts over.
        let turned = (yaw - zero.yaw).remainder(dividingBy: 2 * .pi)
        let nextX = Self.inside(landedX + turned / Self.yawForWidth)
        let nextY = Self.inside(landedY + (pitch - zero.pitch) / Self.pitchForHeight)
        guard nextX != x || nextY != y else { return false }
        x = nextX
        y = nextY
        return true
    }

    private static func inside(_ value: Double) -> Double { min(max(value, 0), 1) }

    static func == (a: LaserAim, b: LaserAim) -> Bool {
        a.x == b.x && a.y == b.y && a.fingerLeads == b.fingerLeads
    }
}
