// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Makes a list of adb commands that run one after another, or changes a saved one (#1878):
// a command on each line. The commands read left to right in every language.
Sheet {
    id: sheet
    // The saved command it changes; "" for a new one.
    property string commandId: ""
    property string problem: ""
    cardWidth: 560

    // `saved` is one of the page's saved commands, or null for a new list.
    function show(saved) {
        commandId = saved ? saved.id : ""
        nameField.text = saved ? saved.name : ""
        lines.text = saved ? (saved.commands && saved.commands.length > 0 ? saved.commands.join("\n") : saved.command) : ""
        problem = ""
        open()
        if (saved)
            lines.forceActiveFocus()
        else
            nameField.forceActiveFocus()
    }
    function save() {
        problem = AdbCommands.saveList(commandId, nameField.text, lines.text)
        if (problem.length === 0)
            close()
        else if (typeof problemText.Accessible.announce === "function")
            problemText.Accessible.announce(problem)
    }

    Column {
        width: parent.width
        spacing: 14
        Glides {}
        Txt {
            width: parent.width
            role: "headline"
            wrapMode: Text.WordWrap
            text: sheet.commandId.length > 0 ? qsTr("Edit commands") : qsTr("New list of commands")
        }
        Txt {
            width: parent.width
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("One command on each line, as typed after adb. They run one after another and stop at the first that fails.")
        }
        Rectangle {
            width: parent.width
            height: 38
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHighest
            border.width: nameField.activeFocus ? 2 : 1
            border.color: nameField.activeFocus ? Theme.primary : Theme.outlineVariant
            Field {
                id: nameField
                objectName: "adbListName"
                anchors.fill: parent
                anchors.margins: 10
                maximumLength: 60
                hint: qsTranslate("AdbPage", "Name")
                onAccepted: lines.forceActiveFocus()
            }
        }
        Rectangle {
            width: parent.width
            height: 180
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHighest
            border.width: lines.activeFocus ? 2 : 1
            border.color: lines.activeFocus ? Theme.primary : Theme.outlineVariant
            LayoutMirroring.enabled: false
            LayoutMirroring.childrenInherit: true
            Flickable {
                id: scroller
                anchors.fill: parent
                anchors.margins: 10
                contentWidth: width
                contentHeight: Math.max(height, lines.implicitHeight)
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                FieldArea {
                    id: lines
                    objectName: "adbListLines"
                    width: scroller.width
                    height: Math.max(implicitHeight, scroller.height)
                    horizontalAlignment: TextEdit.AlignLeft
                    font.family: Theme.fontMono
                    font.pixelSize: Theme.textPx(13)
                    hint: "root\nremount\nshell getprop ro.product.model"
                    Accessible.name: qsTr("Commands, one on each line")
                    onTextChanged: sheet.problem = ""
                    onCursorRectangleChanged: {
                        const at = cursorRectangle
                        if (at.y < scroller.contentY)
                            scroller.contentY = at.y
                        else if (at.y + at.height > scroller.contentY + scroller.height)
                            scroller.contentY = at.y + at.height - scroller.height
                    }
                }
            }
            ScrollRail { flick: scroller }
        }
        Txt {
            id: problemText
            objectName: "adbListProblem"
            visible: text.length > 0
            width: parent.width
            role: "bodySmall"
            color: Theme.error
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
            text: sheet.problem
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                variant: "text"
                text: qsTranslate("AdbPage", "Cancel")
                onClicked: sheet.close()
            }
            Button {
                objectName: "adbListSave"
                enabled: lines.text.trim().length > 0
                text: qsTranslate("AdbPage", "Save")
                onClicked: sheet.save()
            }
        }
    }
}
