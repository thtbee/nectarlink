// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// Home's notifications card: the phone's latest notifications.
HomeCardFrame {
    id: feed
    required property Item home
    required property HomeLayoutController arrange
    required property Item page
    required property HomeHistorySheet historySheet
    required property NotificationAppSheet appSheet
    required property NotificationImageSheet imagePreviewSheet
}
