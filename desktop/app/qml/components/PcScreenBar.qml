// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The bar of another PC's window: which of its screens shows, one notice, and
// the buttons. In a strip of its own above the picture (`floating` off), so
// it never lies on that PC's own title bars; in full screen it comes down
// from the middle of the top edge, as narrow as its buttons.
Rectangle {
    id: bar
    // The window (PcScreenWindow).
    required property var win
    property bool floating: false
    // What the window says now, in one line; "" for nothing.
    property string notice: ""
    signal menuRequested(Item from, bool byKeyboard)

    readonly property alias hovered: hover.hovered
    // One of its buttons has the keyboard.
    readonly property bool holdsFocus: {
        for (let item = win.activeFocusItem; item; item = item.parent) {
            if (item === bar)
                return true
        }
        return false
    }

    implicitHeight: 44
    implicitWidth: leading.width + buttons.width + 28
    color: floating ? Theme.overlayFill : "#121212"
    bottomLeftRadius: floating ? Theme.radiusMd : 0
    bottomRightRadius: floating ? Theme.radiusMd : 0

    HoverHandler { id: hover }
    // Not through to the picture under it.
    MouseArea {
        anchors.fill: parent
        enabled: bar.floating
        acceptedButtons: Qt.AllButtons
        onWheel: (wheel) => wheel.accepted = true
    }

    Row {
        id: leading
        anchors.left: parent.left
        anchors.leftMargin: 10
        anchors.verticalCenter: parent.verticalCenter
        spacing: 10

        Txt {
            objectName: "pcScreenName"
            visible: !bar.floating
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, Math.max(60, bar.width * 0.22))
            leftPadding: 4
            role: "label"
            verbatim: true
            color: "white"
            text: bar.win.deviceName
        }
        // Its screens, by the numbers its own settings show; only with several.
        Rectangle {
            objectName: "pcScreenPicker"
            visible: bar.win.screens.length > 1
            anchors.verticalCenter: parent.verticalCenter
            width: screenRow.width + 4
            height: 32
            radius: Theme.pill(height)
            color: Qt.rgba(1, 1, 1, 0.11)
            Marker {
                readonly property Item shown: {
                    const at = bar.win.screens.findIndex(s => s.shown)
                    return at >= 0 && screenRepeater.count > at ? screenRepeater.itemAt(at) : null
                }
                at: shown ? { key: shown.modelData.id, x: screenRow.x + shown.x, y: screenRow.y + shown.y,
                              width: shown.width, height: shown.height } : null
                radius: Theme.pill(28)
                color: "white"
            }
            Row {
                id: screenRow
                x: 2
                anchors.verticalCenter: parent.verticalCenter
                Repeater {
                    id: screenRepeater
                    model: bar.win.screens
                    delegate: Rectangle {
                        id: screen
                        required property var modelData
                        objectName: "pcScreen" + modelData.number
                        width: 32
                        height: 28
                        radius: Theme.pill(height)
                        color: Qt.rgba(1, 1, 1, screenHover.hovered && !modelData.shown ? 0.14 : 0)
                        border.width: Theme.focusVisible(screen) ? 2 : 0
                        border.color: Theme.primaryOnDark
                        activeFocusOnTab: true
                        Accessible.role: Accessible.RadioButton
                        Accessible.name: [qsTranslate("PcScreenWindow", "Screen %1").arg(Format.digits(modelData.number)),
                                          modelData.name].filter(t => t.length > 0).join(", ")
                        Accessible.checkable: true
                        Accessible.checked: Boolean(modelData.shown)
                        Accessible.onPressAction: screen.pick()
                        function pick() { Mirror.pickScreen(bar.win.mirrorKey, modelData.id) }
                        Keys.onPressed: (event) => {
                            if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                                return
                            if (!event.isAutoRepeat)
                                screen.pick()
                            event.accepted = true
                        }
                        Txt {
                            anchors.centerIn: parent
                            role: "label"
                            text: Format.digits(screen.modelData.number)
                            color: screen.modelData.shown ? "#121212" : "white"
                        }
                        HoverHandler { id: screenHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: screen.pick() }
                    }
                }
            }
        }
        // The monitor that shows, by name: a number alone can be hard to place.
        Txt {
            objectName: "pcScreenMonitorName"
            readonly property var shown: bar.win.screens.find(s => s.shown) || ({})
            visible: text.length > 0 && (bar.floating || bar.width > 640)
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, 160)
            elide: Text.ElideRight
            role: "caption"
            verbatim: true
            color: Qt.rgba(1, 1, 1, 0.72)
            text: shown.name || ""
        }
    }

    // The one notice: between the screens and the buttons, so it covers nothing.
    Rectangle {
        id: noticePill
        objectName: "pcScreenNotice"
        readonly property real room: buttons.x - (leading.x + leading.width) - 24
        visible: !bar.floating && bar.notice.length > 0 && room > 60
        width: Math.min(noticeText.implicitWidth + 28, room)
        height: 30
        radius: Theme.pill(height)
        // In the middle of the window where it fits, else of its room.
        x: Math.max(leading.x + leading.width + 12, Math.min((parent.width - width) / 2, buttons.x - width - 12))
        anchors.verticalCenter: parent.verticalCenter
        color: Qt.rgba(1, 1, 1, 0.11)
        Accessible.role: Accessible.AlertMessage
        Accessible.name: bar.notice
        Txt {
            id: noticeText
            anchors.verticalCenter: parent.verticalCenter
            x: 14
            width: Math.min(implicitWidth, noticePill.width - 28)
            role: "caption"
            size: 12
            color: "white"
            text: bar.notice
        }
    }

    Row {
        id: buttons
        anchors.right: parent.right
        anchors.rightMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2

        Txt {
            objectName: "pcScreenRecording"
            visible: bar.win.info.recording === true
            anchors.verticalCenter: parent.verticalCenter
            rightPadding: 6
            role: "code"
            size: 12
            color: Theme.errorOnDark
            text: bar.win.recordingTime
        }
        IconButton {
            readonly property bool on: bar.win.pc.sound === true
            iconPath: on ? Icons.speaker : Icons.soundOff
            iconColor: "white"
            label: on ? qsTranslate("PcScreenWindow", "Stop playing its sound here")
                      : qsTranslate("PcScreenWindow", "Play its sound here")
            onClicked: Mirror.togglePcSound(bar.win.mirrorKey)
        }
        IconButton {
            iconPath: Icons.camera
            iconColor: "white"
            label: qsTranslate("PcScreenWindow", "Copy screenshot")
            onClicked: Mirror.screenshotClipboard(bar.win.mirrorKey)
        }
        IconButton {
            iconPath: Icons.resize
            iconColor: "white"
            label: bar.win.fullscreen ? qsTranslate("MirrorWindow", "Exit fullscreen (F11)")
                                      : qsTranslate("MirrorWindow", "Enter fullscreen (F11)")
            onClicked: bar.win.toggleFullscreen()
        }
        IconButton {
            id: moreButton
            objectName: "pcScreenMore"
            iconPath: Icons.more
            lit: bar.win.menuOpen
            iconColor: lit ? Theme.primaryOnDark : "white"
            label: qsTranslate("MirrorWindow", "More")
            Accessible.role: Accessible.ButtonMenu
            onClicked: bar.menuRequested(moreButton, Theme.focusVisible(moreButton))
        }
    }
}
