// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// How sharp and how smooth the PC's screen comes: the picture's short side, and pictures a second.
struct ScreenQuality: Equatable, Sendable {
    static let heights = [480, 720, 1080, 1440]
    static let usual = ScreenQuality(height: 1080, rate: 60)

    var height: Int
    var rate: Int

    /// What this iPhone's screen can show.
    static func rates(display: Int) -> [Int] { display > 60 ? [30, 60, 90] : [30, 60] }

    /// The picture's longest side, as the PC is asked for it.
    var longSide: UInt32 {
        switch height {
        case 480: 854
        case 1080: 1920
        case 1440: 2560
        default: 1280
        }
    }

    var bitrate: UInt32 {
        let base: UInt32 = switch height {
        case 480: 2_000_000
        case 1080: 8_000_000
        case 1440: 12_000_000
        default: 4_000_000
        }
        return rate > 60 ? min(base * 2, 20_000_000) : rate > 30 ? base * 3 / 2 : base
    }

    /// Over the internet the picture is no sharper than this, so it keeps up.
    func through(internet: Bool) -> ScreenQuality {
        internet ? ScreenQuality(height: min(height, 720), rate: min(rate, 30)) : self
    }

    var title: String { "\(height)p · \(rate) fps" }
}
