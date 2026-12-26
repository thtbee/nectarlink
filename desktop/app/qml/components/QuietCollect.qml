// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Frees QML's unused memory at a moment when nothing moves.
//
// Before Qt 6.12.2 the app has it freed in one go (cpp/frame_log.cpp says
// why), which takes up to about 30 ms: in the middle of a scroll, that shows.
// `request()` after something that leaves a lot behind, such as a new page,
// does it a second later, so Qt's own comes less often. If anything in the
// app moves then, or a mouse button is down, it waits until all has been still
// for a moment, for a minute at most. Several requests are one, and once it's
// done nothing runs until the next. Goes with the switch in frame_log.cpp.
Timer {
    id: quiet

    // False where Qt frees it in small steps: `request()` does nothing.
    property bool needed: AppController.collectsAtOnce()
    // From the request to the first look, in ms.
    property int delay: 1000
    // How long nothing may have moved by then.
    property int stillFor: 300
    // How long after the request it gives up.
    property int patience: 60000
    // For the tests.
    property var stillMs: () => AppController.stillForMs()
    property var collect: () => gc()

    property double _until: 0

    function request() {
        if (!needed)
            return
        // The first question starts watching the windows.
        stillMs()
        _until = Date.now() + patience
        interval = delay
        restart()
    }

    onTriggered: {
        const still = stillMs()
        if (still >= stillFor) {
            collect()
        } else if (Date.now() < _until) {
            // The soonest it can have been still for long enough.
            interval = stillFor - still
            restart()
        }
    }
}
