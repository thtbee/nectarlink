// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The call in progress on the phone: who, for how long, and its controls.
// They change what the phone does; On PC moves the call's sound here (call.audio).
Card {
    id: card

    // Ticks once a second for the call's clock.
    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized
    property real now: Date.now()
    Timer {
        interval: 1000
        repeat: true
        running: card.visible && card.windowShown && PhoneCall.since > 0
        triggeredOnStart: true
        onTriggered: card.now = Date.now()
    }
    property bool keypad: false
    // Keys pressed on this call, as the phone's keypad would show them.
    property string pressed: ""
    Connections {
        target: PhoneCall
        function onActiveChanged() {
            card.keypad = false
            card.pressed = ""
        }
    }

    function clock(ms) {
        const s = Math.max(0, Math.floor(ms / 1000))
        const h = Math.floor(s / 3600)
        const m = Math.floor((s % 3600) / 60)
        const ss = String(s % 60).padStart(2, "0")
        return h > 0 ? h + ":" + String(m).padStart(2, "0") + ":" + ss : m + ":" + ss
    }

    // A round toggle with its name under it.
    component Control: Column {
        id: control
        property string iconPath
        property string label
        property bool on: false
        signal clicked
        width: 60
        spacing: 6
        IconButton {
            anchors.horizontalCenter: parent.horizontalCenter
            width: 44; height: 44
            tonal: !control.on
            iconPath: control.iconPath
            // On (muted, held, sound here): the filled glyph.
            iconFilled: control.on
            label: control.label
            iconColor: control.on ? (Theme.graphite ? Theme.surface : Theme.primaryContent)
                                  : Theme.secondaryContainerContent
            Rectangle {
                z: -1
                anchors.fill: parent
                radius: Theme.pill(height)
                visible: control.on
                color: Theme.graphite ? Theme.surfaceContent : Theme.primary
            }
            onClicked: control.clicked()
        }
        Txt {
            anchors.horizontalCenter: parent.horizontalCenter
            role: "caption"
            muted: !control.on
            text: control.label
        }
    }

    Column {
        width: parent.width
        spacing: 14

        Item {
            width: parent.width
            height: heading.height
            Txt { id: heading; anchors.left: parent.left; text: qsTr("On a call"); role: "label"; muted: true }
            Txt {
                anchors.right: parent.right
                role: "label"
                color: PhoneCall.held ? Theme.warning : Theme.surfaceContentVariant
                text: PhoneCall.held ? qsTr("On hold")
                    : PhoneCall.since > 0 ? card.clock(card.now - PhoneCall.since) : ""
            }
        }

        Row {
            width: parent.width
            spacing: 12
            Avatar {
                id: avatar
                anchors.verticalCenter: parent.verticalCenter
                width: 44; height: 44
                // A number alone has no letter worth showing.
                name: PhoneCall.number.length > 0 || PhoneCall.app.length > 0 ? PhoneCall.caller : ""
                iconPath: PhoneCall.number.length > 0 || PhoneCall.app.length > 0 ? "" : Icons.person
                photo: PhoneCall.callerPhoto
                emphasized: true
            }
            Column {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - avatar.width - parent.spacing
                spacing: 2
                Txt {
                    width: parent.width
                    role: "title"
                    text: PhoneCall.caller
                    elide: Text.ElideRight
                }
                Txt {
                    width: parent.width
                    visible: text.length > 0
                    role: "bodySmall"
                    muted: true
                    text: card.pressed.length > 0 ? card.pressed
                        : PhoneCall.app.length > 0 ? qsTr("%1 call").arg(PhoneCall.app) : PhoneCall.number
                    elide: Text.ElideLeft
                }
            }
        }

        // ---- What the phone does on the call ----
        Row {
            // App calls come with no controls of the phone's: On PC stands alone then.
            visible: PhoneCall.controls || PhoneCall.callAudioAvailable
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 6
            Control {
                visible: PhoneCall.controls
                iconPath: PhoneCall.muted ? Icons.micOff : Icons.mic
                label: PhoneCall.muted ? qsTr("Muted") : qsTr("Mute")
                on: PhoneCall.muted
                onClicked: PhoneCall.setMute(!PhoneCall.muted)
            }
            Control {
                visible: PhoneCall.controls
                iconPath: Icons.speaker
                label: qsTr("Speaker")
                on: PhoneCall.speaker
                onClicked: PhoneCall.setSpeakerOn(!PhoneCall.speaker)
            }
            // The call's sound on this PC: a toggle like Speaker, lit while it's here.
            Control {
                visible: PhoneCall.callAudioAvailable
                iconPath: Icons.desktop
                label: qsTr("On PC")
                on: PhoneCall.callAudio
                onClicked: PhoneCall.moveCallAudio(!PhoneCall.callAudio)
            }
            Control {
                visible: PhoneCall.canHold || PhoneCall.held
                iconPath: Icons.pause
                label: PhoneCall.held ? qsTr("Resume") : qsTr("Hold")
                on: PhoneCall.held
                onClicked: PhoneCall.setHold(!PhoneCall.held)
            }
            Control {
                visible: PhoneCall.controls
                iconPath: Icons.dialpad
                label: qsTr("Keypad")
                on: card.keypad
                onClicked: card.keypad = !card.keypad
            }
        }

        Grid {
            id: keys
            visible: PhoneCall.controls && card.keypad
            anchors.horizontalCenter: parent.horizontalCenter
            columns: 3
            columnSpacing: 10
            rowSpacing: 8
            Repeater {
                model: ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"]
                delegate: Rectangle {
                    id: key
                    required property string modelData
                    width: 64; height: 40
                    radius: Theme.pill(height)
                    color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.outlineVariant
                    scale: keyTap.pressed ? Theme.pressScale : 1
                    Behavior on scale { enabled: !Theme.reduceMotion; SpringAnimation { spring: Theme.springSnappy; damping: Theme.dampingSnappy } }
                    activeFocusOnTab: true
                    function press() {
                        PhoneCall.press(modelData)
                        card.pressed = (card.pressed + modelData).slice(-24)
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: modelData
                    Accessible.onPressAction: press()
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            key.press()
                            event.accepted = true
                        }
                    }
                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: -3
                        radius: parent.radius + 3
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.primary
                        visible: Theme.focusVisible(key)
                    }
                    Txt { anchors.centerIn: parent; role: "title"; text: key.modelData }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { id: keyTap; onTapped: key.press() }
                }
            }
        }

        Txt {
            width: parent.width
            // An app call (#434) has no mute, speaker or keypad to unlock.
            visible: !PhoneCall.controls && PhoneCall.canEnd && PhoneCall.app.length === 0
            role: "caption"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("Mute, speaker and keypad need Elevated on the phone (Android 12 or later).")
        }

        // ---- Bluetooth HFP / PC call audio (Linux only) ----
        Row {
            visible: PhoneCall.hfpDetail.length > 0
            width: parent.width
            spacing: 10
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - (hfpAction.visible ? hfpAction.width + parent.spacing : 0)
                role: "caption"
                muted: !PhoneCall.hfpConnected
                color: PhoneCall.hfpConnected ? Theme.primary : Theme.surfaceContentVariant
                wrapMode: Text.WordWrap
                text: PhoneCall.hfpDetail
            }
            Button {
                id: hfpAction
                anchors.verticalCenter: parent.verticalCenter
                visible: !PhoneCall.hfpConnected
                variant: "tonal"
                size: "sm"
                text: PhoneCall.hfpAvailable ? qsTr("Connect PC audio") : qsTr("Bluetooth settings")
                onClicked: {
                    if (PhoneCall.hfpAvailable)
                        PhoneCall.connectPcAudio()
                    else
                        PhoneCall.openBluetoothSettings()
                }
            }
        }

        // ---- Volume and hanging up ----
        Row {
            visible: PhoneCall.canEnd
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 18
            IconButton {
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.volumeDown
                label: qsTr("Call volume down")
                onClicked: PhoneCall.volume(false)
            }
            FocusScope {
                id: end
                anchors.verticalCenter: parent.verticalCenter
                width: 72; height: 44
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("End call")
                Accessible.onPressAction: PhoneCall.end()
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        PhoneCall.end()
                        event.accepted = true
                    }
                }
                Rectangle {
                    id: endBody
                    anchors.fill: parent
                    radius: Theme.pill(height)
                    color: Theme.error
                    scale: endTap.pressed ? Theme.pressScale : 1
                    Behavior on scale { SpringAnimation { spring: Theme.springSnappy; damping: Theme.dampingSnappy } }
                    Rectangle {
                        anchors.fill: parent
                        radius: parent.radius
                        color: Theme.errorContent
                        opacity: endTap.pressed ? 0.16 : (endHover.hovered ? 0.08 : 0)
                    }
                    Icon {
                        anchors.centerIn: parent
                        size: 24
                        name: Icons.callEnd
                        color: Theme.errorContent
                    }
                }
                Rectangle {
                    anchors.fill: endBody
                    anchors.margins: -3
                    radius: endBody.radius + 3
                    color: "transparent"
                    border.width: 2
                    border.color: Theme.primary
                    visible: Theme.focusVisible(end)
                }
                HoverHandler { id: endHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { id: endTap; onTapped: PhoneCall.end() }
            }
            IconButton {
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.volumeUp
                label: qsTr("Call volume up")
                onClicked: PhoneCall.volume(true)
            }
        }
    }
}
