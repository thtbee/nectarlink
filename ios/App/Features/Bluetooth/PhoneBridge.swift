// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// How a PC's Bluetooth connection to this iPhone stands, as the PC last said
/// (`docs/protocol/bluetooth.md`). iOS gives a paired PC what it gives a watch: notifications,
/// calls, what plays and the battery, with no NectarLink open here.
struct PhoneBridge: Equatable, Sendable {
    enum Part: String, Sendable {
        /// Not set up on the PC.
        case off
        /// Set up, and nothing came yet.
        case setup
        /// This iPhone doesn't allow it, or the pairing has to be made again.
        case blocked
        case on

        /// A word this version doesn't know is as good as not set up.
        init(word: String) { self = Part(rawValue: word) ?? .off }
    }

    /// What there is to do next.
    enum Step: Equatable, Sendable {
        /// Start it on the PC.
        case setUp
        case wait
        /// Turn on "Share System Notifications", or pair again when that's on.
        case allow
        case nothing
    }

    var notifications = Part.off
    var media = Part.off
    var battery = Part.off

    init(notifications: String, media: String, battery: String) {
        self.notifications = Part(word: notifications)
        self.media = Part(word: media)
        self.battery = Part(word: battery)
    }

    init() {}

    var step: Step {
        let all = [notifications, media, battery]
        if all.allSatisfy({ $0 == .off }) { return .setUp }
        // Notifications are what it's for: what they need comes first.
        if notifications == .blocked { return .allow }
        if notifications == .on { return .nothing }
        return .wait
    }
}
