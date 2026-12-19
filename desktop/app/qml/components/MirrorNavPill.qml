// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// The phone's Back, Home and Recents keys in the mirror window, beside
// the toolbar or under it.
Rectangle {
    id: navPill
    required property Window win
    required property Item toolbar
}
