// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// What a program shows in the opened Island: always its name, then its text,
// its lines and when it ends or resets. All of it is the program's own text,
// drawn plain.
Column {
    id: details
    required property Window islandWin
    readonly property var status: islandWin.status
    readonly property string time: islandWin.statusTime
    readonly property var rows: {
        if (status === null)
            return []
        const rows = status.lines.slice()
        if (time.length > 0)
            rows.push({ label: time, value: "" })
        return rows
    }
    // With a row to spare the text has its own, under the name.
    readonly property bool roomy: rows.length < 3
    spacing: 1

    Item {
        width: details.width
        height: nameText.height
        Txt {
            id: nameText
            objectName: "islandStatusName"
            // Anchored, so it starts at the right in a right-to-left language.
            anchors.left: parent.left
            width: Math.min(implicitWidth, details.width)
            role: "title"
            size: 13
            weight: Font.DemiBold
            color: details.islandWin.ink
            text: details.status !== null ? details.status.program : ""
        }
        Txt {
            objectName: "islandStatusBeside"
            visible: !details.roomy && width > 24
            anchors { left: nameText.right; leftMargin: 8; right: parent.right; verticalCenter: nameText.verticalCenter }
            role: "caption"
            size: 11
            color: details.islandWin.wash(0.85)
            text: details.status !== null ? details.status.text : ""
        }
    }
    Txt {
        objectName: "islandStatusText"
        visible: details.roomy
        width: details.width
        role: "caption"
        size: 11
        color: details.islandWin.wash(0.85)
        text: details.status !== null ? details.status.text : ""
    }
    Repeater {
        model: details.rows
        Item {
            id: row
            required property var modelData
            width: details.width
            height: rowLabel.height
            Txt {
                id: rowLabel
                anchors.left: parent.left
                width: Math.min(implicitWidth, rowValue.text.length > 0 ? row.width * 0.6 : row.width)
                role: "caption"
                size: 11
                color: details.islandWin.wash(0.68)
                text: row.modelData.label
            }
            Txt {
                id: rowValue
                visible: text.length > 0
                anchors { left: rowLabel.right; leftMargin: 8; right: parent.right }
                horizontalAlignment: Text.AlignRight
                role: "caption"
                size: 11
                color: details.islandWin.ink
                text: row.modelData.value
            }
        }
    }
}
