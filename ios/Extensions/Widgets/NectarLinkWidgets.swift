// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI
import WidgetKit

@main
struct NectarLinkWidgets: WidgetBundle {
    var body: some Widget {
        PCWidget()
        DeckWidget()
        LockControl()
        WakeControl()
        RingControl()
        DeckTileControl()
        ClipboardControl()
    }
}
