// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Part of an agent's permissions (AgentsSection): which devices it may use,
// all of them unless the user picks, and what it no longer asks about.
Column {
    id: limits
    required property string clientId
    // The devices it may use, by ID; null for all of them.
    property var allowed: null
    // The local automation API has no devices of its own to choose.
    property bool choosesDevices: true
    // The actions the user always allows it.
    property var remembered: []
    readonly property var paired: { try { return JSON.parse(Agents.devices) } catch (e) { return [] } }
    readonly property bool limited: Array.isArray(allowed)

    spacing: 6

    Glides {}
    AgentWords { id: words }

    Item {
        visible: limits.choosesDevices
        width: parent.width
        height: Math.max(devicesText.implicitHeight, devicesToggle.height)
        Column {
            id: devicesText
            anchors { left: parent.left; right: devicesToggle.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                text: qsTr("Only chosen devices")
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: limits.limited
                      ? qsTr("Devices you pair later stay out until you choose them here.")
                      : qsTr("This agent may use every paired device.")
            }
        }
        Toggle {
            id: devicesToggle
            anchors { right: parent.right; verticalCenter: parent.verticalCenter }
            label: qsTr("Only chosen devices")
            checked: limits.limited
            onToggled: (on) => Agents.limitDevices(limits.clientId, on)
        }
    }
    Repeater {
        model: limits.choosesDevices && limits.limited ? limits.paired : []
        Item {
            required property var modelData
            width: limits.width
            height: Math.max(deviceName.implicitHeight, deviceToggle.height)
            Txt {
                id: deviceName
                anchors { left: parent.left; leftMargin: 16; right: deviceToggle.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                elide: Text.ElideRight
                textFormat: Text.PlainText
                text: modelData.name
            }
            Toggle {
                id: deviceToggle
                anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                label: modelData.name
                checked: limits.limited && limits.allowed.indexOf(modelData.id) >= 0
                onToggled: (on) => Agents.allowDevice(limits.clientId, modelData.id, on)
            }
        }
    }

    Txt {
        width: parent.width
        topPadding: 6
        visible: limits.remembered.length > 0
        text: qsTr("Always allowed")
    }
    Repeater {
        model: SyncModel { rows: limits.remembered }
        Item {
            required property string rid
            width: limits.width
            height: Math.max(actionName.implicitHeight, askButton.height)
            Txt {
                id: actionName
                anchors { left: parent.left; leftMargin: 16; right: askButton.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                wrapMode: Text.WordWrap
                text: words.titleFor(rid, rid)
            }
            Button {
                id: askButton
                anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                variant: "text"
                size: "sm"
                text: qsTr("Ask again")
                onClicked: Agents.askAgain(limits.clientId, rid)
            }
        }
    }
}
