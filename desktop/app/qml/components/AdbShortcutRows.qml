// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Shortcuts and rules: a global shortcut for each saved adb command
// or list (#1878). None has keys until they're set. Only there while adb
// commands are on and one is saved.
Column {
    id: card

    // [{ id, name, keys }], as AdbCommands has them.
    property var saved: []
    // The keys the desktop uses where it keeps the shortcuts itself (Wayland),
    // as DesktopShortcutRows has them; null elsewhere.
    property var desktop: null
    // The app's other shortcuts than the one of this command: [{ name, keys }].
    property var others: (id) => []

    ListRow {
        width: parent.width
        iconPath: StrokeIcons.keyboard
        title: qsTr("Saved adb commands")
        description: qsTr("Run one from any app, on the phone NectarLink shows. A notification says when it's done.")
    }
    Repeater {
        model: SyncModel { rows: card.saved }
        delegate: ListRow {
            id: row
            required property string json
            required property int index
            readonly property var modelData: JSON.parse(json)
            readonly property string keys: modelData.keys || ""
            readonly property string label: qsTr("Shortcut for %1").arg(modelData.name)
            width: card.width
            subRow: true
            title: modelData.name
            reason: field.visible ? field.problem : ""
            Row {
                spacing: 12
                HotkeyField {
                    id: field
                    objectName: "adbShortcut:" + row.modelData.id
                    anchors.verticalCenter: parent.verticalCenter
                    visible: card.desktop === null
                    value: row.keys
                    label: row.label
                    others: card.others(row.modelData.id)
                    onRecorded: (keys) => AdbCommands.setKeys(row.modelData.id, keys)
                }
                Txt {
                    objectName: "adbDesktopKey:" + row.modelData.id
                    anchors.verticalCenter: parent.verticalCenter
                    readonly property string key: card.desktop !== null && card.desktop.keys[row.modelData.id] || ""
                    visible: card.desktop !== null && row.keys.length > 0
                    text: key.length > 0 ? key : qsTranslate("DesktopShortcutRows", "No key")
                    role: "label"
                    muted: key.length === 0
                }
                Toggle {
                    objectName: "adbDesktopToggle:" + row.modelData.id
                    anchors.verticalCenter: parent.verticalCenter
                    visible: card.desktop !== null
                    label: row.label
                    checked: row.keys.length > 0
                    // Only what it's offered with: the desktop keeps the key.
                    onToggled: (on) => AdbCommands.setKeys(row.modelData.id, on ? "Ctrl+Alt+" + (row.index + 1) % 10 : "")
                }
            }
        }
    }
}
