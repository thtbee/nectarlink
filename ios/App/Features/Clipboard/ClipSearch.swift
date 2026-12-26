// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore

/// Looking for something in the clipboard history: by its text, its device, or the word for a picture.
enum ClipSearch {
    static func matching(_ clips: [ClipboardHistoryEntry], _ search: String) -> [ClipboardHistoryEntry] {
        let query = search.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return clips }
        return clips.filter { clip in
            [clip.text, clip.deviceName, clip.kind == .image ? HistoryText.picture : ""]
                .contains { $0.localizedStandardContains(query) }
        }
    }
}
