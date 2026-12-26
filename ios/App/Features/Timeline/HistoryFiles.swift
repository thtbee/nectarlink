// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// The file a timeline entry is about, while it's still on this iPhone.
@MainActor
enum HistoryFiles {
    /// `target` is what the core kept: one path a line. Nil for several files, and for one that's gone.
    static func url(_ target: String) -> URL? {
        let path = target.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !path.isEmpty, !path.contains("\n") else { return nil }
        guard let url = ReceivedStore.url(forStored: path), FileManager.default.fileExists(atPath: url.path) else { return nil }
        return url
    }
}
