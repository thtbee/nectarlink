// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Picks what a click on a tray icon does (#914): the actions in a list, the
// current one checked. `ask(title, actions, current, onPick)` opens it. Each
// action is `{ value, label, icon, group }`, and a divider sits between
// groups. Picking one closes the sheet and calls `onPick(value)`; Escape, a
// click outside or Close leaves the choice as it was. Another tray icon's
// rows (#911) can ask with their own list.
Sheet {
    id: sheet
    property string title
    property var actions: []
    property string current
    // Called with the picked value; cleared once it's called or the sheet closes.
    property var onPick: null

    function ask(title, actions, current, onPick) {
        sheet.title = title
        sheet.actions = actions
        sheet.current = current
        sheet.onPick = onPick
        open()
    }
    function pick(value) {
        const done = sheet.onPick
        sheet.onPick = null
        close()
        if (done)
            done(value)
    }
    // The option for `value`, for tests.
    function optionFor(value) {
        for (let i = 0; i < options.count; i++) {
            const item = options.itemAt(i)
            if (item && item.modelData.value === value)
                return item.button
        }
        return null
    }

    onOpenedChanged: if (!opened) sheet.onPick = null
    cardWidth: 400

    Column {
        width: parent.width
        spacing: 12
        Txt { width: parent.width; text: sheet.title; role: "headline"; wrapMode: Text.WordWrap }
        Column {
            width: parent.width
            spacing: 2
            Repeater {
                id: options
                model: sheet.actions
                delegate: Column {
                    id: option
                    required property var modelData
                    required property int index
                    readonly property bool picked: modelData.value === sheet.current
                    readonly property Item button: entry
                    width: parent.width
                    spacing: 2
                    Item {
                        visible: option.index > 0 && sheet.actions[option.index - 1].group !== option.modelData.group
                        width: parent.width
                        height: 9
                        Divider { width: parent.width; anchors.verticalCenter: parent.verticalCenter }
                    }
                    Rectangle {
                        id: entry
                        width: parent.width
                        height: 36
                        radius: Theme.radiusSm
                        activeFocusOnTab: true
                        color: option.picked ? Theme.secondaryContainer
                            : (hover.hovered ? Theme.surfaceContainerHigh : "transparent")
                        border.width: Theme.focusVisible(entry) ? 2 : 0
                        border.color: Theme.primary
                        Accessible.role: Accessible.RadioButton
                        Accessible.name: option.modelData.label
                        Accessible.checkable: true
                        Accessible.checked: option.picked
                        Accessible.onPressAction: sheet.pick(option.modelData.value)
                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                sheet.pick(option.modelData.value)
                                event.accepted = true
                            }
                        }
                        Icon {
                            id: actionIcon
                            anchors.left: parent.left
                            anchors.leftMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            size: Theme.iconSm
                            name: option.modelData.icon || ""
                            color: option.picked ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                        }
                        Txt {
                            anchors.left: actionIcon.right
                            anchors.leftMargin: 12
                            anchors.right: check.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            role: "body"
                            color: option.picked ? Theme.secondaryContainerContent : Theme.surfaceContent
                            text: option.modelData.label
                            maximumLineCount: 1
                            elide: Text.ElideRight
                        }
                        Icon {
                            id: check
                            anchors.right: parent.right
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            size: Theme.iconSm
                            visible: option.picked
                            name: Icons.check
                            color: Theme.secondaryContainerContent
                        }
                        HoverHandler { id: hover; cursorShape: Theme.controlCursor }
                        TapHandler { onTapped: sheet.pick(option.modelData.value) }
                    }
                }
            }
        }
        Row {
            anchors.right: parent.right
            Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
        }
    }
}
