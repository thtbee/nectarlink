// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Which phone a trigger-action rule is for, under its row in Settings,
// Shortcuts and rules. Shown once there's something to choose, or when the
// phone the rule names isn't paired any more.
ListRow {
    id: row
    // The rule as Preferences.automationRulesJson has it, and the paired
    // devices as SettingsLogic lists them.
    property var rule: ({})
    property var devices: []

    readonly property var phones: devices.filter((d) => d.role !== "pc")
    readonly property string deviceId: rule.device || ""
    readonly property bool gone: deviceId.length > 0 && !phones.some((p) => p.id === deviceId)
    readonly property bool shown: phones.length > 1 || gone

    visible: shown
    title: qsTr("Phone")
    reason: gone ? qsTr("This rule's phone isn't paired any more, so it doesn't run. Choose another.") : ""

    Segmented {
        objectName: "automationRulePhone:" + row.rule.id
        options: [{ value: "", label: qsTr("Any phone") }]
            .concat(row.phones.map((p) => ({ value: p.id, label: p.name })))
        value: row.deviceId
        onPicked: (value) => Preferences.setAutomationRuleDevice(row.rule.id, value)
    }
}
