// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Says so when macOS keeps NectarLink from reading the clipboard, which
// otherwise only shows as copies that never reach the phone.
Card {
    id: card
    required property Item page
    property bool blocked: page.onMac && AppController.clipboardBlocked()

    // Settings' search doesn't find it while there's nothing to say.
    readonly property bool platformExcluded: !blocked

    objectName: "clipboardAccessCard"
    visible: blocked

    Connections {
        target: card.page
        // Back from System Settings, or this page opened again.
        function onActiveChanged() {
            if (card.page.onMac && card.page.active)
                card.blocked = AppController.clipboardBlocked()
        }
    }
    Timer {
        interval: 2000
        repeat: true
        running: card.blocked && card.page.active
        onTriggered: card.blocked = AppController.clipboardBlocked()
    }

    ListRow {
        width: parent.width
        iconPath: StrokeIcons.lock
        title: qsTranslate("SettingsPage", "Clipboard access")
        description: qsTranslate("SettingsPage", "macOS doesn't let NectarLink read what you copy, so nothing is sent from this Mac. Allow it in System Settings › Privacy & Security.")
        Button {
            objectName: "clipboardAccessAllowButton"
            variant: "tonal"
            size: "sm"
            text: qsTranslate("SettingsPage", "Allow…")
            onClicked: AppController.openClipboardSettings()
        }
    }
}
