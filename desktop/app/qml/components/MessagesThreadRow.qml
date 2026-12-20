// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A conversation in the Messages list (MessagesPage's ThreadRow).
Item {
    required property Item page
    required property Selection threadSel
    required property string threadId
    required property string title
    required property string snippet
    required property real date
    required property int unread
    required property int fresh
    required property bool group
    required property string photo
    required property bool isChat
    required property string appName
    required property string appIcon
    required property string lastSender

    id: row
    readonly property bool selected: row.threadId === Messages.thread
    // Chosen among others to delete, mark unread...
    readonly property bool picked: threadSel.has(row.threadId)
    // Only the phone's own SMS app can mark texts read, so the one being
    // read here would otherwise keep its unread look.
    readonly property int shownUnread: selected ? 0 : row.unread
    // The new ones, which the phone has a notification for: the badge counts those, and
    // the others (left or marked unread) are only bold.
    readonly property int shownFresh: selected ? 0 : row.fresh
    height: 72
    activeFocusOnTab: true
    Accessible.role: Accessible.ListItem
    Accessible.name: row.title + (row.isChat && row.appName ? " (" + row.appName + ")" : "") + ". " + row.snippet
    Accessible.onPressAction: open()
    function open() {
        page.composing = false
        page.composeRecipients = []
        Messages.openThread(row.threadId)
    }
    // A click: Ctrl (Cmd) toggles it, Shift selects up to it, and while
    // selecting any click does; otherwise it opens.
    function activate(modifiers) {
        const ctrl = (modifiers & Qt.ControlModifier) !== 0
        const shift = (modifiers & Qt.ShiftModifier) !== 0
        if (!threadSel.click(row.threadId, page.threadOrder, ctrl, shift))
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
             : row.selected ? Theme.secondaryContainer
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
        RoundedImage {
            anchors.fill: parent
            radius: width / 2
            visible: row.photo.length > 0 && status === Image.Ready
            source: row.photo
            sourceSize: Qt.size(80, 80)
            fillMode: Image.PreserveAspectCrop
        }
        Avatar {
            anchors.fill: parent
            visible: row.photo.length === 0
            // A contact's initial; a number (no letter to show) or a group gets an icon.
            readonly property bool named: !/^[\d+(#*]/.test(row.title)
            name: row.group || !named ? "" : row.title
            iconPath: row.group ? Icons.messages : named ? "" : Icons.person
            hue: named && !row.group ? page.hueOf(row.title) : -1
            emphasized: row.shownUnread > 0
        }
        Rectangle {
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: -2
            anchors.bottomMargin: -2
            width: 18; height: 18
            radius: 9
            visible: row.isChat && row.appIcon.length > 0 && appBadgeImg.status === Image.Ready
            color: Theme.surface
            RoundedImage {
                id: appBadgeImg
                anchors.centerIn: parent
                width: 14; height: 14
                radius: 7
                source: row.appIcon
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
        visible: threadSel.active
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
                text: row.title
                role: "body"
                weight: row.shownUnread > 0 ? 700 : 500
                elide: Text.ElideRight
            }
            Rectangle {
                id: appTag
                anchors.left: name.right
                anchors.leftMargin: 6
                anchors.verticalCenter: name.verticalCenter
                visible: row.isChat && row.appName.length > 0
                height: 18
                width: appTagTxt.implicitWidth + 12
                radius: 9
                color: row.selected ? Theme.surfaceContainerHigh : Theme.surfaceContainerHighest
                Txt {
                    id: appTagTxt
                    anchors.centerIn: parent
                    role: "label"
                    size: 10
                    muted: true
                    text: row.appName
                }
            }
            Txt {
                id: when
                anchors.right: parent.right
                anchors.baseline: name.baseline
                text: page.shortTime(row.date)
                role: "bodySmall"
                color: row.shownUnread > 0 ? Theme.primary : Theme.surfaceContentVariant
            }
        }
        Item {
            width: parent.width
            height: snippetText.height
            Txt {
                id: snippetText
                anchors.left: parent.left
                anchors.right: badge.visible ? badge.left : parent.right
                anchors.rightMargin: 8
                text: {
                    const s = row.snippet || ""
                    const sender = row.lastSender || ""
                    if (row.isChat && row.group && sender.length > 0 && s.indexOf(sender + ":") !== 0)
                        return sender + ": " + s
                    return s
                }
                role: "bodySmall"
                muted: row.shownUnread === 0
                weight: row.shownUnread > 0 ? 650 : 400
                maximumLineCount: 1
                elide: Text.ElideRight
            }
            Rectangle {
                id: badge
                anchors.right: parent.right
                anchors.verticalCenter: snippetText.verticalCenter
                visible: row.shownFresh > 0
                width: Math.max(20, count.implicitWidth + 10)
                height: 20
                radius: 10
                color: Theme.primary
                Txt {
                    id: count
                    anchors.centerIn: parent
                    text: row.shownFresh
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
                page.openThreadMenu(row, mouse.x, mouse.y, row.threadId)
            else
                row.activate(mouse.modifiers)
        }
        onPressAndHold: (mouse) => {
            if (mouse.source !== Qt.MouseEventNotSynthesized)
                page.openThreadMenu(row, mouse.x, mouse.y, row.threadId)
        }
    }
}
