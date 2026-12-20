// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home's quick actions: mirror, send, clipboard, find phone, camera and
// webcam, as chosen.
HomeCardFrame {
    id: quickFrame
    required property Item home
    required property HomeLayoutController arrange
    required property AppsSheet appsSheet
    required property HomeClipboardSheet clipboardSheet
}
