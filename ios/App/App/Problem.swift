// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore

/// Something that didn't work, in words for the user.
struct Problem: Identifiable, Equatable, Sendable {
    let id = UUID()
    let text: String

    init(_ text: String) {
        self.text = text
    }

    /// `pc` is the name of the PC it was about.
    init(_ error: any Error, pc: String? = nil) {
        self.init(Self.describe(error, pc: pc))
    }

    static func == (a: Problem, b: Problem) -> Bool { a.text == b.text }

    /// Why the core didn't do it. Its own reasons are for the log, never for the screen.
    static func describe(_ error: any Error, pc: String? = nil) -> String {
        let pc = pc ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
        guard let error = error as? NectarlinkError else {
            if let error = error as? AppModel.NotRunning { return error.text }
            return String(localized: "problem.other", defaultValue: "That didn't work. Try again.")
        }
        switch error {
        case .Offline:
            return String(localized: "problem.offline", defaultValue: "\(pc) is offline.")
        case .Timeout:
            return String(localized: "problem.timeout", defaultValue: "\(pc) didn't answer.")
        case .NotPaired:
            return String(localized: "problem.not_paired", defaultValue: "\(pc) isn't paired any more.")
        case .Denied:
            return String(localized: "problem.denied", defaultValue: "\(pc) doesn't allow this iPhone to do that.")
        case .Declined:
            return String(localized: "problem.declined", defaultValue: "It was declined on \(pc).")
        case .VersionTooOld(let thisDevice):
            return thisDevice
                ? String(localized: "problem.update_iphone", defaultValue: "Update NectarLink on this iPhone first.")
                : String(localized: "problem.update_pc", defaultValue: "Update NectarLink on \(pc), then try again.")
        case .Unsupported:
            return String(localized: "problem.unsupported", defaultValue: "\(pc) can't do that.")
        case .NotFound:
            return String(localized: "problem.not_found", defaultValue: "It isn't there any more.")
        case .TooLarge:
            return String(localized: "problem.too_large", defaultValue: "It's too large to send.")
        case .NoSpace:
            return String(localized: "problem.no_space", defaultValue: "Not enough space on \(pc).")
        case .QueueFull(let kind, _, _, _):
            return switch kind {
            case .tooManyItems:
                String(localized: "problem.queue_items", defaultValue: "Too many things are waiting already. Let some of them go first.")
            case .bytesLimit:
                String(localized: "problem.queue_size", defaultValue: "The files that are waiting take too much space. Let some of them go first.")
            case .clipboardImageTooLarge:
                String(localized: "problem.picture_too_large", defaultValue: "The picture is too large for the clipboard. Send it as a file.")
            }
        case .PcUnlockRefused(let reason) where reason == .tooOften:
            return String(
                localized: "problem.unlock_too_often", defaultValue: "\(pc) was asked to unlock too often. Try again later, or unlock it on the PC."
            )
        case .InvalidPairingLink:
            return String(localized: "problem.not_our_code", defaultValue: "That isn't a NectarLink code.")
        case .Network:
            return String(localized: "problem.network", defaultValue: "Couldn't reach \(pc).")
        default:
            return String(localized: "problem.other", defaultValue: "That didn't work. Try again.")
        }
    }
}
