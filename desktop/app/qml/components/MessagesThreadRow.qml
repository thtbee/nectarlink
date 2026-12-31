// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A conversation in the Messages list (MessagesPage's ThreadRow).
Item {
    required property Item page
    required property Selection threadSel

    id: row
    property var thread
    // The list is being filled anew (ListGlides).
    property bool quiet: false
    readonly property Glide glide: Glide { item: row; moves: !row.quiet }
    ListView.onAdd: if (!quiet) glide.come(0, Theme.rowTravel)
    readonly property bool selected: thread.id === Messages.thread
    // Chosen among others to delete, mark unread...
    readonly property bool picked: threadSel.has(thread.id)
    readonly property bool isChat: !!thread.isChat
    // Only the phone's own SMS app can mark texts read, so the one being
    // read here would otherwise keep its unread look.
    readonly property int unread: selected ? 0 : thread.unread
    // The new ones, which the phone has a notification for: the badge counts those, and
    // the others (left or marked unread) are only bold.
    readonly property int fresh: selected ? 0 : thread.fresh === undefined ? thread.unread : thread.fresh
    height: 72
    activeFocusOnTab: true
    Accessible.role: Accessible.ListItem
    Accessible.name: thread.title + (isChat && thread.appName ? " (" + thread.appName + ")" : "")
        + (unread > 0 ? ", " + qsTranslate("MessagesPage", "%n unread", "", unread) : "") + ". " + thread.snippet
    Accessible.selected: selected
    Accessible.onPressAction: open()
    function open() {
        page.openConversation(thread.id)
    }
    // A click: Ctrl (Cmd) toggles it, Shift selects up to it, and while
    // selecting any click does; otherwise it opens.
    function activate(modifiers) {
        const ctrl = (modifiers & Qt.ControlModifier) !== 0
        const shift = (modifiers & Qt.ShiftModifier) !== 0
        if (!threadSel.click(thread.id, page.threadOrder, ctrl, shift))
            open()
    }
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            activate(event.modifiers)
            event.accepted = true
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 8
        radius: Theme.radiusLg
        color: row.picked ? Theme.primaryContainer
             : row.selected ? Theme.pageFill(Theme.secondaryContainer)
             : rowHover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
             : "transparent"
        border.width: Theme.focusVisible(row) ? 2 : 0
        border.color: Theme.primary
    }
    Item {
        id: face
        anchors.left: parent.left
        anchors.leftMargin: 20
        anchors.verticalCenter: parent.verticalCenter
        width: 40; height: 40
        Avatar {
            anchors.fill: parent
            photo: row.thread.photo
            // A contact's initial; a number (no letter to show) or a group gets an icon.
            readonly property bool named: !/^[\d+(#*]/.test(row.thread.title)
            name: row.thread.group || !named ? "" : row.thread.title
            iconPath: row.thread.group ? Icons.messages : named ? "" : Icons.person
            hue: named && !row.thread.group ? page.hueOf(row.thread.title) : -1
            emphasized: row.unread > 0
        }
        Rectangle {
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: -2
            anchors.bottomMargin: -2
            width: 18; height: 18
            radius: 9
            visible: row.isChat && !!row.thread.appIcon && row.thread.appIcon.length > 0 && appBadgeImg.status === Image.Ready
            color: Theme.surface
            RoundedImage {
                id: appBadgeImg
                anchors.centerIn: parent
                width: 14; height: 14
                radius: 7
                source: row.thread.appIcon || ""
                sourceSize: Qt.size(28, 28)
                fillMode: Image.PreserveAspectCrop
            }
        }
    }
    // Chosen: a check over the picture; selecting: a ring to choose it by.
    Rectangle {
        // On the picture's top left corner, its top right when mirrored.
        x: LayoutMirroring.enabled ? face.x + face.width + 4 - width : face.x - 4
        y: face.y - 4
        width: 22; height: 22
        radius: 11
        visible: scale > 0
        scale: threadSel.active ? 1 : 0
        Lively on scale {}
        color: row.picked ? Theme.primary : Theme.surface
        border.width: 2
        border.color: row.picked ? Theme.primary : Theme.outline
        Icon {
            anchors.centerIn: parent
            size: 16
            visible: row.picked
            name: Icons.check
            color: Theme.primaryContent
        }
    }
    Column {
        anchors.left: face.right
        anchors.leftMargin: 12
        anchors.right: parent.right
        anchors.rightMargin: 20
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2
        Item {
            width: parent.width
            height: name.height
            Txt {
                id: name
                anchors.left: parent.left
                width: Math.min(implicitWidth, parent.width - when.width - (appTag.visible ? appTag.width + 12 : 8))
                text: row.thread.title
                role: "body"
                weight: row.unread > 0 ? 700 : 500
                elide: Text.ElideRight
            }
            Rectangle {
                id: appTag
                anchors.left: name.right
                anchors.leftMargin: 6
                anchors.verticalCenter: name.verticalCenter
                visible: row.isChat && !!row.thread.appName && row.thread.appName.length > 0
                height: 18
                width: appTagTxt.implicitWidth + 12
                radius: 9
                color: row.selected ? Theme.surfaceContainerHigh : Theme.surfaceContainerHighest
                Txt {
                    id: appTagTxt
                    anchors.centerIn: parent
                    role: "label"
                    verbatim: true
                    size: 10
                    muted: true
                    text: row.thread.appName || ""
                }
            }
            Txt {
                id: when
                anchors.right: parent.right
                anchors.baseline: name.baseline
                text: Format.shortTime(row.thread.date)
                role: "bodySmall"
                color: row.unread > 0 ? Theme.primary : Theme.surfaceContentVariant
            }
        }
        Item {
            width: parent.width
            height: snippet.height
            Txt {
                id: snippet
                anchors.left: parent.left
                anchors.right: badge.visible ? badge.left : parent.right
                anchors.rightMargin: 8
                text: {
                    const s = row.thread.snippet || ""
                    const sender = row.thread.lastSender || ""
                    if (row.isChat && row.thread.group && sender.length > 0 && s.indexOf(sender + ":") !== 0)
                        return sender + ": " + s
                    return s
                }
                role: "bodySmall"
                muted: row.unread === 0
                weight: row.unread > 0 ? 650 : 400
                maximumLineCount: 1
                elide: Text.ElideRight
            }
            Rectangle {
                id: badge
                anchors.right: parent.right
                anchors.verticalCenter: snippet.verticalCenter
                visible: row.fresh > 0
                scale: row.fresh > 0 ? 1 : 0
                Lively on scale {}
                width: Math.max(20, count.implicitWidth + 10)
                height: 20
                radius: 10
                color: Theme.primary
                Txt {
                    id: count
                    anchors.centerIn: parent
                    text: row.fresh
                    role: "label"
                    size: 11
                    color: Theme.primaryContent
                }
            }
        }
    }
    HoverHandler { id: rowHover; cursorShape: Qt.PointingHandCursor }
    // Click, or right-click (press and hold on a touch screen) for what can be done with it.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onClicked: (mouse) => {
            if (mouse.button === Qt.RightButton)
                page.openThreadMenu(row, mouse.x, mouse.y, row.thread)
            else
                row.activate(mouse.modifiers)
        }
        onPressAndHold: (mouse) => {
            if (mouse.source !== Qt.MouseEventNotSynthesized)
                page.openThreadMenu(row, mouse.x, mouse.y, row.thread)
        }
    }
}
