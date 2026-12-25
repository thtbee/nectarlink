// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Which phone a trigger-action rule is for, in Settings, Shortcuts and rules:
// under the row of a rule, and in the editor of a new one. Shown once there's something to choose, or when the
// phone the rule names isn't paired any more.
ListRow {
    id: row
    // The rule as Preferences.automationRulesJson has it (a new one has only
    // its phone), and the paired devices as SettingsLogic lists them.
    property var rule: ({})
    property var devices: []

    // The phone's ID, or "" for any.
    signal picked(string device)

    readonly property var phones: devices.filter((d) => d.role !== "pc")
    readonly property string deviceId: rule.device || ""
    readonly property bool gone: deviceId.length > 0 && !phones.some((p) => p.id === deviceId)
    readonly property bool shown: phones.length > 1 || gone

    visible: shown
    title: qsTr("Phone")
    reason: gone ? qsTr("This rule's phone isn't paired any more, so it doesn't run. Choose another.") : ""

    Segmented {
        objectName: "automationRulePhone:" + (row.rule.id || "new")
        options: [{ value: "", label: qsTr("Any phone") }]
            .concat(row.phones.map((p) => ({ value: p.id, label: p.name })))
        value: row.deviceId
        onPicked: (value) => row.picked(value)
    }
}
