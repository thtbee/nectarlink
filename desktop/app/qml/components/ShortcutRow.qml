// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Shortcuts and rules: a global shortcut that has no keys until
// they're set, on a row of its own.
ListRow {
    id: row
    // The Preferences property its keys are in.
    property string setting
    // What the shortcut does, for screen readers.
    property string label
    // The app's other shortcuts: [{ name, keys }].
    property var others: []

    reason: field.problem
    HotkeyField {
        id: field
        objectName: row.setting
        value: Preferences[row.setting]
        label: row.label
        others: row.others
        onRecorded: (keys) => Preferences[row.setting] = keys
    }
}
