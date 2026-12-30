// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import QtQuick.Window
import app.nectarlink

// Where to attach from in Messages, above the composer's attach button. It
// grows out of the button and fades where it is, as a ContextMenu does.
Item {
    id: attachMenu
    required property Item page
    required property Item composer
    required property FilePicker imageFileDialog
    required property PhonePickerSheet phonePicker

    anchors.fill: parent
    z: 60
    readonly property bool opened: page.attachMenuOpen
    visible: opened || fade.running
    enabled: opened
    property point origin: Qt.point(0, 0)
    property real _seen: 0
    MotionSpring {
        id: grown
        feel: Theme.springMove
        prompt: true
        enabled: !Theme.reduceMotion
        restDistance: 0.002
        restSpeed: 0.05
    }
    NumberAnimation {
        id: fade
        target: attachMenu
        property: "_seen"
        duration: Theme.fadeFast
    }
    onOpenedChanged: {
        if (opened) {
            origin = composer.attachButton.mapToItem(page, 0, 0)
            if (_seen === 0)
                grown.jump(0)
            grown.target = 1
            attachCard.forceActiveFocus(Qt.PopupFocusReason)
        }
        grown.kick()
        fade.stop()
        fade.to = opened ? 1 : 0
        fade.easing.type = opened ? Easing.OutCubic : Easing.InQuad
        fade.start()
    }

    Shortcut {
        sequence: "Esc"
        enabled: page.active && page.attachMenuOpen && !ModalStack.top(page.Window.window)
        onActivated: page.attachMenuOpen = false
    }
    MouseArea {
        anchors.fill: parent
        onClicked: page.attachMenuOpen = false
    }

    Picture {
        id: picture
        // From the button's left edge, or its right one in a right-to-left language.
        x: Math.max(8, Math.min(LayoutMirroring.enabled ? attachMenu.origin.x + composer.attachButton.width - width : attachMenu.origin.x,
            page.width - width - 8))
        y: attachMenu.origin.y - height - 6
        width: attachCard.width
        height: attachCard.height
        on: (grown.running || fade.running) && !Theme.reduceMotion
        opacity: attachMenu._seen
        transform: Scale {
            origin.x: attachMenu.origin.x + composer.attachButton.width / 2 - picture.x
            origin.y: picture.height
            xScale: Theme.menuScale + (1 - Theme.menuScale) * grown.value
            yScale: xScale
        }
    }
    Rectangle {
        id: attachCard
        parent: picture.place
        width: 220
        height: attachCol.height + 10
        radius: Theme.radiusMd
        color: Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest
        border.width: 1
        border.color: Theme.outlineVariant
        Accessible.role: Accessible.PopupMenu
        Accessible.name: qsTranslate("MessagesPage", "Attach from")
        // Clicks on the card are its own.
        MouseArea { anchors.fill: parent }

        Column {
            id: attachCol
            anchors.left: parent.left
            anchors.leftMargin: 5
            y: 5
            width: parent.width - 10
            spacing: 2

            Repeater {
                model: [
                    { source: "computer", icon: Icons.desktop, label: qsTranslate("MessagesPage", "From this computer") },
                    { source: "phone", icon: Icons.phone, label: qsTranslate("MessagesPage", "From the phone") }
                ]
                delegate: Rectangle {
                    id: attachItem
                    required property var modelData
                    function choose() {
                        page.attachMenuOpen = false
                        if (modelData.source === "phone")
                            phonePicker.show()
                        else
                            imageFileDialog.pick()
                    }
                    width: attachCol.width
                    height: 34
                    radius: Theme.radiusSm
                    activeFocusOnTab: true
                    color: attachHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    border.width: Theme.focusVisible(attachItem) ? 2 : 0
                    border.color: Theme.primary
                    Accessible.role: Accessible.MenuItem
                    Accessible.name: modelData.label
                    Accessible.onPressAction: attachItem.choose()
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            attachItem.choose()
                            event.accepted = true
                        }
                    }
                    Row {
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 10
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: 18
                            name: attachItem.modelData.icon
                            color: Theme.surfaceContentVariant
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            text: attachItem.modelData.label
                        }
                    }
                    HoverHandler { id: attachHover; cursorShape: Theme.controlCursor }
                    TapHandler { onTapped: attachItem.choose() }
                }
            }
        }
    }
}
