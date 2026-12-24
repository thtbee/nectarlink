// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI
import WidgetKit

@main
struct NectarLinkWidgets: WidgetBundle {
    var body: some Widget {
        LockControl()
        WakeControl()
        RingControl()
        DeckTileControl()
        ClipboardControl()
        SoundActivityWidget()
    }
}
