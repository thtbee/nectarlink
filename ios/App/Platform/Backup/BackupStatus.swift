// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore

/// How a PC's backup of this iPhone's photos is going, as the PC said it last
/// (docs/protocol/photos.md §2.9). The PC alone knows which photos it has.
struct BackupStatus: Codable, Equatable, Sendable {
    enum Step: String, Codable, Sendable {
        case off, waiting, wifi, looking, copying, done, denied, full, folder, failed
    }

    var step: Step
    /// Whether the PC backs up videos too.
    var videos = false
    /// Still to copy, while it copies or when it was cut short.
    var left = 0
    /// Backed up so far.
    var copied = 0
    /// Couldn't be copied, and are tried again later.
    var held = 0
    /// When everything there was had last been copied.
    var finished: Date?

    var isActive: Bool { step == .looking || step == .copying }

    /// What's still true once the PC is out of reach.
    var whileAway: BackupStatus {
        guard isActive else { return self }
        var status = self
        status.step = .waiting
        return status
    }
}

extension BackupStatus {
    init(_ backup: PhotoBackup) {
        self.init(
            step: Step(backup.step), videos: backup.videos, left: Int(backup.left), copied: Int(backup.copied), held: Int(backup.held),
            finished: backup.finished.map { Date(timeIntervalSince1970: TimeInterval($0)) }
        )
    }
}

extension BackupStatus.Step {
    init(_ step: PhotoBackupStep) {
        self = switch step {
        case .off: .off
        case .waiting, .unknown: .waiting
        case .wifi: .wifi
        case .looking: .looking
        case .copying: .copying
        case .done: .done
        case .denied: .denied
        case .full: .full
        case .folder: .folder
        case .failed: .failed
        }
    }
}
