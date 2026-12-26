// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// What the Backup page says about a PC and about how a round ended.
enum BackupWords {
    static func left(_ count: Int) -> String {
        String(localized: "backup.left", defaultValue: "\(count) left to copy")
    }

    /// - Parameter knows: Whether the PC's app says how its backup goes.
    static func state(_ status: BackupStatus?, isConnected: Bool, knows: Bool) -> String {
        guard let status else {
            if isConnected, !knows {
                return String(localized: "backup.pc_old", defaultValue: "Update NectarLink on this PC to see its backup here.")
            }
            return isConnected
                ? String(localized: "backup.asking", defaultValue: "Asking the PC")
                : String(localized: "backup.not_heard", defaultValue: "Shows here once this PC is connected.")
        }
        return switch status.step {
        case .off: String(localized: "backup.off", defaultValue: "Off. Turn on Photo backup on the PC, in Settings under Photos.")
        case .waiting where !isConnected && status.left > 0:
            String(localized: "backup.paused", defaultValue: "\(status.left) left to copy. Goes on when this PC is connected.")
        case .waiting:
            isConnected
                ? String(localized: "backup.soon", defaultValue: "Starts in a moment")
                : String(localized: "backup.away", defaultValue: "Goes on when this PC is connected.")
        case .wifi: String(localized: "backup.wifi", defaultValue: "Waits until this iPhone is on the same network as the PC.")
        case .looking: String(localized: "backup.looking", defaultValue: "Looking for new photos")
        case .copying: left(status.left)
        case .done: String(localized: "backup.done", defaultValue: "Up to date")
        case .denied: String(localized: "backup.denied", defaultValue: "This iPhone and the PC don't share photos. Turn that on here and on the PC.")
        case .full: String(localized: "backup.full", defaultValue: "The drive with the backup folder is full.")
        case .folder: String(localized: "backup.folder", defaultValue: "The PC can't write to the backup folder.")
        case .failed: String(localized: "backup.failed", defaultValue: "Something went wrong on the PC. It tries again by itself.")
        }
    }

    /// What to say when a round after a tap didn't end well. Nil when the PC's own line says it.
    static func end(_ result: BackupRound.Result?) -> String? {
        switch result {
        case .unreachable:
            String(localized: "backup.unreachable", defaultValue: "No PC answered. Check that it's on and that NectarLink runs there.")
        case .noAnswer: String(localized: "backup.no_answer", defaultValue: "The PC didn't start a backup. Check NectarLink there.")
        case .standstill:
            String(localized: "backup.standstill", defaultValue: "Nothing moved for a while, so the backup paused. Your PC goes on with the rest next time.")
        case .stopped: String(localized: "backup.stopped", defaultValue: "Stopped. Your PC goes on with the rest next time.")
        case .finished, .wifi, .off, .denied, .full, .folder, .failed, nil: nil
        }
    }
}
