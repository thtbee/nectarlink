// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI
import WidgetKit

@main
struct NectarLinkWidgets: WidgetBundle {
    var body: some Widget {
        PCWidget()
        DeckWidget()
        TaskLiveActivity()
        LockControl()
        WakeControl()
        RingControl()
        DeckTileControl()
        ClipboardControl()
        SoundActivityWidget()
    }
}
