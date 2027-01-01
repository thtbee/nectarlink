// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.extras as PlasmaExtras
import org.kde.kirigami as Kirigami
import "../code/widget.js" as Widget

// A paired device: how it is, its buttons, and a place to drop files on.
// Its name is someone else's text: plain, always.
Item {
    id: item

    required property var widget
    required property var device

    readonly property int level: Widget.level(device)
    readonly property bool dropping: (area.containsDrag && area.target === device.id) || widget.dropTarget === device.id
    // Whether the pointer is on it, and whether the keyboard is on a button of it.
    readonly property alias pointed: pointer.hovered
    readonly property bool reached: ring.visualFocus || clipboard.visualFocus || files.visualFocus
        || clear.visualFocus || clearAll.visualFocus || keep.visualFocus || notificationReached
    readonly property bool clearable: Widget.clearable(device)
    // Clearing goes on the phone too, so it asks first, here. The ID it asks
    // about: this row can become another device's meanwhile.
    property string askedFor: ""
    readonly property bool asking: askedFor !== "" && askedFor === device.id && clearable
    readonly property string question: i18nc("@info %1 is a device",
        "Clear all notifications from %1? They will also be cleared on the phone.", Widget.oneLine(device.name))
    readonly property string note: widget.notes[device.id] || ""

    readonly property var notifications: Widget.notificationsOf(widget.notifications, device)
    readonly property bool notificationReached: {
        for (let i = 0; i < notes.count; i++) {
            if (notes.itemAt(i) && notes.itemAt(i).reached)
                return true
        }
        return false
    }
    // As high as it is without them.
    readonly property real leastHeight: implicitHeight - (list.visible ? list.implicitHeight + column.spacing : 0)

    onNotificationsChanged: Widget.sync(entries, notifications)

    ListModel { id: entries }

    implicitWidth: Kirigami.Units.gridUnit * 16
    implicitHeight: column.implicitHeight + Kirigami.Units.largeSpacing * 2

    Accessible.role: Accessible.Grouping
    Accessible.name: device.name
    Accessible.description: widget.describe(device)

    onDeviceChanged: if (askedFor !== device.id || !Widget.clearable(device)) askedFor = ""
    Keys.onEscapePressed: event => {
        event.accepted = asking
        askedFor = ""
    }
    // Closed without an answer, it doesn't ask the next time it's opened.
    Connections {
        target: item.widget
        function onExpandedChanged() {
            if (!item.widget.expanded)
                item.askedFor = ""
        }
    }

    HoverHandler { id: pointer }

    // How Plasma shows what's under the pointer.
    PlasmaExtras.Highlight {
        anchors.fill: parent
        visible: item.dropping
        hovered: true
    }

    ColumnLayout {
        id: column
        anchors {
            left: parent.left
            right: parent.right
            verticalCenter: parent.verticalCenter
            margins: Kirigami.Units.largeSpacing
        }
        spacing: Kirigami.Units.smallSpacing

        RowLayout {
            spacing: Kirigami.Units.largeSpacing

            DeviceIcon {
                Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                device: item.device
            }

            ColumnLayout {
                spacing: 0

                Kirigami.Heading {
                    Layout.fillWidth: true
                    level: 4
                    text: Widget.oneLine(item.device.name)
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    maximumLineCount: 1
                }
                PlasmaComponents.Label {
                    Layout.fillWidth: true
                    visible: text !== ""
                    text: item.dropping ? i18nc("@info while files are dragged over a device", "Drop to send here")
                        : item.asking ? item.question
                        : item.note !== "" ? item.note : item.widget.connection(item.device)
                    textFormat: Text.PlainText
                    font: Kirigami.Theme.smallFont
                    opacity: 0.75
                    wrapMode: Text.Wrap
                    maximumLineCount: item.asking ? 5 : 3
                    elide: Text.ElideRight
                }
            }

            PlasmaComponents.Label {
                visible: item.level >= 0
                text: item.widget.percent(item.level)
                textFormat: Text.PlainText
                color: Widget.low(item.device) ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
            }
        }

        Flow {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            visible: !item.asking && (Plasmoid.configuration.showRing || Plasmoid.configuration.showClipboard
                || Plasmoid.configuration.showFiles || Plasmoid.configuration.showClear)

            PlasmaComponents.ToolButton {
                id: ring
                visible: Plasmoid.configuration.showRing
                enabled: item.device.online
                icon.name: item.device.ringing ? "notifications-disabled-symbolic" : "notifications-symbolic"
                text: item.device.ringing ? i18nc("@action:button", "Stop ringing") : i18nc("@action:button makes the phone ring", "Ring")
                Accessible.description: item.device.name
                onClicked: item.widget.press(item.device.ringing ? "stop_ring" : "ring", item.device)
            }
            PlasmaComponents.ToolButton {
                id: clipboard
                visible: Plasmoid.configuration.showClipboard
                enabled: item.device.online
                icon.name: "edit-copy-symbolic"
                text: i18nc("@action:button", "Send clipboard")
                Accessible.description: item.device.name
                onClicked: item.widget.press("send_clipboard", item.device)
            }
            PlasmaComponents.ToolButton {
                id: files
                visible: Plasmoid.configuration.showFiles
                icon.name: "document-send-symbolic"
                text: i18nc("@action:button", "Send files…")
                Accessible.description: item.device.name
                onClicked: item.widget.chooseFiles(item.device)
            }
            PlasmaComponents.ToolButton {
                id: clear
                visible: Plasmoid.configuration.showClear
                enabled: item.clearable
                icon.name: "edit-clear-all-symbolic"
                text: i18nc("@action:button", "Clear notifications…")
                Accessible.description: item.device.name
                onClicked: {
                    const reason = visualFocus ? Qt.TabFocusReason : Qt.OtherFocusReason
                    item.askedFor = item.device.id
                    keep.forceActiveFocus(reason)
                }
            }
        }

        Flow {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            visible: item.asking

            PlasmaComponents.ToolButton {
                id: clearAll
                icon.name: "edit-clear-all-symbolic"
                text: i18nc("@action:button", "Clear all")
                Accessible.description: item.question
                onClicked: {
                    item.askedFor = ""
                    item.widget.press("clear_notifications", item.device)
                }
            }
            PlasmaComponents.ToolButton {
                id: keep
                icon.name: "dialog-cancel-symbolic"
                text: i18nc("@action:button", "Cancel")
                Accessible.description: item.question
                onClicked: item.askedFor = ""
            }
        }

        ColumnLayout {
            id: list
            visible: entries.count > 0
            spacing: Kirigami.Units.smallSpacing

            Repeater {
                id: notes
                model: entries

                NotificationItem {
                    required property var model
                    Layout.fillWidth: true
                    Layout.topMargin: Kirigami.Units.smallSpacing
                    widget: item.widget
                    entry: JSON.parse(model.entry)
                }
            }
        }
    }

    DropArea {
        id: area
        // The device the files came over: this row can become another's meanwhile.
        property string target: ""
        anchors.fill: parent
        onEntered: drag => {
            drag.accepted = drag.hasUrls
            target = item.device.id
            if (drag.hasUrls)
                item.widget.dragEntered()
        }
        onExited: item.widget.dragLeft(false)
        onDropped: drop => {
            const device = Widget.withId(item.widget.devices, target)
            if (device)
                item.widget.sendFiles(device, drop.urls)
            item.widget.dragLeft(true)
            drop.accept(Qt.CopyAction)
        }
    }
}
