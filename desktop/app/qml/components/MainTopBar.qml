// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// The main window's title bar: back to Home, the page's title and the
// screen sharing pill. Its action buttons are placed with it in MainWindow.
Item {
    required property Window window
    required property Item topBarActions
}
