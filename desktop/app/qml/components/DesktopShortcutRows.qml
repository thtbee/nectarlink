// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Shortcuts and rules, where the desktop keeps the global shortcuts
// (Wayland): the keys it really uses, and a button to its own page for them.
Column {
    id: rows

    // { keys: { <id>: "Ctrl+Alt+S" }, canChange }, or null where the app sets
    // its shortcuts itself.
    readonly property var desktop: {
        try { return JSON.parse(Preferences.desktopShortcutsJson || "null") } catch (e) { return null }
    }
    readonly property bool shown: desktop !== null
    readonly property var shortcuts: [
        { id: "command-palette", icon: StrokeIcons.search, title: qsTranslate("SettingsPage", "Command palette"), description: qsTranslate("SettingsPage", "Open from any app.") },
        { id: "shelf", icon: StrokeIcons.folder, title: qsTranslate("SettingsPage", "Shelf"), description: qsTranslate("SettingsPage", "Toggle screen-edge shelf.") },
        { id: "take-photo", icon: StrokeIcons.camera, title: qsTranslate("SettingsPage", "Take photo"), description: qsTranslate("SettingsPage", "Take a photo with the phone and paste it.") },
        { id: "scan-document", icon: Icons.scan, title: qsTranslate("SettingsPage", "Scan document"), description: qsTranslate("SettingsPage", "Scan a document with the phone and paste it.") },
        // Off until it's turned on, so the desktop doesn't ask about a
        // shortcut nobody wanted. `suggested` is the key it's offered with.
        { id: "lock-phone", icon: StrokeIcons.lock, title: qsTranslate("SettingsPage", "Lock phone"), description: qsTranslate("SettingsPage", "Works from any app."), setting: "lockPhoneHotkey", suggested: "Ctrl+Alt+P" }
    ]

    visible: shown
    Component.onCompleted: Preferences.refreshDesktopShortcuts()

    Repeater {
        model: rows.shown ? rows.shortcuts : []
        delegate: Column {
            id: shortcutDelegate
            required property var modelData
            readonly property string setting: modelData.setting || ""
            readonly property bool on: setting.length === 0 || Preferences[setting].length > 0
            readonly property string key: on && rows.desktop && rows.desktop.keys[modelData.id] || ""
            width: rows.width
            ListRow {
                width: parent.width
                iconPath: shortcutDelegate.modelData.icon
                title: shortcutDelegate.modelData.title
                description: shortcutDelegate.modelData.description
                Row {
                    spacing: 12
                    Txt {
                        objectName: "desktopShortcut:" + shortcutDelegate.modelData.id
                        anchors.verticalCenter: parent.verticalCenter
                        visible: shortcutDelegate.on
                        text: shortcutDelegate.key.length > 0 ? shortcutDelegate.key : qsTr("No key")
                        role: "label"
                        muted: shortcutDelegate.key.length === 0
                    }
                    Toggle {
                        objectName: "desktopShortcutToggle:" + shortcutDelegate.modelData.id
                        anchors.verticalCenter: parent.verticalCenter
                        visible: shortcutDelegate.setting.length > 0
                        label: shortcutDelegate.modelData.title
                        checked: shortcutDelegate.on
                        onToggled: (on) => Preferences[shortcutDelegate.setting] = on ? shortcutDelegate.modelData.suggested : ""
                    }
                }
            }
            Divider { width: parent.width }
        }
    }
    ListRow {
        width: parent.width
        iconPath: StrokeIcons.keyboard
        title: qsTr("Your desktop environment manages these shortcuts")
        description: rows.desktop && rows.desktop.canChange
            ? qsTr("On Wayland the keys are set in your desktop's settings, not here.")
            : qsTr("On Wayland the keys are set in your desktop's settings or its config file, not here.")
        Button {
            objectName: "changeDesktopShortcuts"
            visible: Boolean(rows.desktop && rows.desktop.canChange)
            variant: "tonal"
            size: "sm"
            text: qsTr("Change")
            Accessible.name: qsTr("Change shortcuts in your desktop's settings")
            onClicked: Preferences.changeDesktopShortcuts()
        }
    }
}
