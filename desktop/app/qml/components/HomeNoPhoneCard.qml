// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// Home with no phone paired yet: one card in the middle of the page with the
// code to scan in it. This PC waits to be paired only while the card is on
// screen and no dialog (the pairing one, say) is over it.
Item {
    id: noPhone
    required property Item page
    // How tall the page is, to sit in its middle.
    property real room: 0

    visible: DeviceList.count === 0
    height: Math.max(card.height, room)

    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized

    Card {
        id: card
        objectName: "pairCard"
        width: Math.min(parent.width, 580)
        height: implicitHeight
        x: Math.round((parent.width - width) / 2)
        // A little above the middle, where the eye rests.
        y: Math.round(Math.max(0, noPhone.height - height) * 0.42)
        padding: 28
        Column {
            width: parent.width
            spacing: 20
            Column {
                width: parent.width
                spacing: 4
                Txt {
                    width: parent.width
                    role: "headline"
                    text: qsTranslate("HomePage", "Pair your phone")
                    wrapMode: Text.WordWrap
                    Accessible.role: Accessible.Heading
                }
                Txt {
                    width: parent.width
                    role: "body"
                    muted: true
                    text: qsTranslate("HomePage", "Your phone's screen, files, messages and notifications, here on this PC.")
                    wrapMode: Text.WordWrap
                }
            }
            Loader {
                id: pairing
                width: parent.width
                // Its own size once it's there, and the code's room before.
                height: item ? item.implicitHeight : 164
                active: noPhone.visible && noPhone.page.visible && noPhone.windowShown
                    && ModalStack.top(noPhone.Window.window) === null
                source: active ? "qrc:/qt/qml/app/nectarlink/qml/pages/PairingPanel.qml" : ""
                onLoaded: {
                    item.compact = Qt.binding(() => pairing.width >= 400)
                    item.cancellable = false
                    item.width = Qt.binding(() => pairing.width)
                    item.running = true
                }
            }
            Flow {
                width: parent.width
                spacing: 8
                Button {
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.usb
                    text: qsTranslate("HomePage", "Install the app over USB")
                    onClicked: AppController.triggerHighlight("settings:install_phone")
                }
                Button {
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.compass
                    text: qsTranslate("HomePage", "Setup walkthrough")
                    onClicked: Preferences.restartWalkthrough()
                }
                Button {
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.book
                    text: qsTranslate("HomePage", "Features guide")
                    onClicked: AppController.currentPage = "guide"
                }
            }
        }
    }
}
