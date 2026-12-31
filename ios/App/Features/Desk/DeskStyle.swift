// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation

/// How the desk clock looks and what it shows.
struct DeskStyle: Codable, Equatable, Sendable {
    enum Background: String, Codable, CaseIterable, Sendable { case black, graphite, accent }
    enum Face: String, Codable, CaseIterable, Sendable { case theme, sans, serif, mono }

    var background = Background.black
    var face = Face.theme
    /// The hours above the minutes, with the iPhone upright.
    var isStacked = false
    var showsSeconds = false
    var showsDate = true
    var showsMedia = true
    var showsBattery = true
    var showsTasks = true
    var hidesTasksAtNight = false
    var clearsTasksDaily = false
    /// Night by itself between two times.
    var dimsAtNight = true
    /// Minutes after midnight.
    var nightFrom = 22 * 60
    var nightTo = 7 * 60

    private static let key = "desk.style"

    static func load(from defaults: UserDefaults = .standard) -> DeskStyle {
        defaults.data(forKey: key).flatMap { try? JSONDecoder().decode(DeskStyle.self, from: $0) } ?? DeskStyle()
    }

    func save(in defaults: UserDefaults = .standard) {
        if let data = try? JSONEncoder().encode(self) { defaults.set(data, forKey: Self.key) }
    }

    /// Whether it's night by the clock. From 22:00 to 7:00 goes over midnight; the same time twice is never.
    func isNight(minute: Int) -> Bool {
        guard dimsAtNight, nightFrom != nightTo else { return false }
        return nightFrom < nightTo ? (nightFrom..<nightTo).contains(minute) : minute >= nightFrom || minute < nightTo
    }

    static func minute(of date: Date, in calendar: Calendar = .current) -> Int {
        calendar.component(.hour, from: date) * 60 + calendar.component(.minute, from: date)
    }
}

/// Night or day: by the clock, or as it was picked by hand until the clock says otherwise.
struct DeskNight: Equatable, Sendable {
    /// How bright the screen is at night, and while the controls show then.
    static let brightness = 0.02
    static let brightnessAwake = 0.15

    private(set) var byHand: Bool?
    private var byClock = false

    var isNight: Bool { byHand ?? byClock }

    mutating func clock(says isNight: Bool) {
        guard isNight != byClock else { return }
        byClock = isNight
        byHand = nil
    }

    mutating func toggle() { byHand = !isNight }
}

/// Against burn-in everything lit moves together, once a minute, along a figure eight, so no point
/// of the screen shows the same thing all night.
enum DeskDrift {
    static let steps = 16
    static let width = 14.0
    static let height = 12.0

    static func offset(minute: Int) -> CGSize {
        let angle = Double(((minute % steps) + steps) % steps) * .pi / Double(steps / 2)
        return CGSize(width: (sin(angle) * width).rounded(), height: (sin(2 * angle) * height).rounded())
    }
}

/// How big the time is: as wide as there's room, with the drift's room on each side.
enum DeskClockSize {
    /// Width of "00:00" and of "00", for a font size of 1.
    private static func widths(_ face: DeskStyle.Face) -> (wide: Double, tall: Double) {
        switch face {
        case .theme, .sans: (2.65, 1.28)
        case .serif: (2.2, 1.08)
        case .mono: (3.05, 1.24)
        }
    }

    /// - Parameter extra: AM or PM, and seconds: each takes some of the width.
    static func points(in room: CGSize, face: DeskStyle.Face, extra: Int, isStacked: Bool, isSideways: Bool, hasCompany: Bool) -> Double {
        let width = max(room.width - 2 * DeskDrift.width, 0), height = max(room.height - 2 * DeskDrift.height, 0)
        let (wide, tall) = widths(face)
        if isStacked, !isSideways { return min(width / tall, height * (hasCompany ? 0.44 : 0.55) / 1.75) }
        let ems = wide + Double(extra) * 0.6
        return isSideways ? min(width * (hasCompany ? 0.56 : 1) / ems, height * 0.6) : min(width / ems, height * 0.22)
    }
}
