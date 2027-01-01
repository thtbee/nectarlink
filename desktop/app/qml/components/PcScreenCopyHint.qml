// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Says that another PC's monitor here only copies a screen it already has, and
// where to read how it gets one of its own.
Rectangle {
    id: hint
    // The window (PcScreenWindow).
    required property var win

    width: Math.min(parent.width - 48, 560)
    height: content.height + 24
    radius: Theme.radiusMd
    color: Qt.rgba(0.106, 0.106, 0.11, 0.97)
    border.width: 1
    border.color: Qt.rgba(1, 1, 1, 0.14)
    Accessible.role: Accessible.AlertMessage
    Accessible.name: message.text

    Row {
        id: content
        x: 16
        y: 12
        width: parent.width - 24
        spacing: 8
        Column {
            width: parent.width - closeButton.width - parent.spacing
            spacing: 2
            Txt {
                id: message
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                color: "white"
                text: qsTranslate("PcScreenWindow", "This copies a screen %1 already has. For one more, %1 needs a virtual display driver.").arg(hint.win.deviceName)
            }
            Txt {
                id: link
                objectName: "pcScreenCopyHintLink"
                activeFocusOnTab: true
                role: "label"
                color: Theme.primaryOnDark
                font.underline: linkHover.hovered || Theme.focusVisible(link)
                text: qsTranslate("PcScreenWindow", "How to set it up")
                Accessible.role: Accessible.Link
                Accessible.name: text
                Accessible.onPressAction: Links.open("pcAsMonitor")
                Keys.onPressed: (event) => {
                    if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                        return
                    Links.open("pcAsMonitor")
                    event.accepted = true
                }
                HoverHandler { id: linkHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: Links.open("pcAsMonitor") }
            }
        }
        IconButton {
            id: closeButton
            objectName: "pcScreenCopyHintClose"
            iconPath: Icons.close
            iconColor: "white"
            label: qsTranslate("SettingsPage", "Close")
            onClicked: Mirror.closeCopyHint(hint.win.mirrorKey)
        }
    }
}
