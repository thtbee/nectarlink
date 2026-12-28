// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The call on the phone, in one row: who, for how long, and its controls,
// under the name where the card is narrow. While it rings, the controls are
// Answer, Silence and Decline. They change what the phone does; On PC moves
// the call's sound here (call.audio).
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

    // It rings and wasn't answered yet: Answer and Decline stand in for the
    // controls of a call.
    readonly property bool ringing: PhoneCall.ringing
    // Hold and the volume, behind the three dots.
    readonly property var moreEntries: {
        const out = []
        if (PhoneCall.canHold || PhoneCall.held)
            out.push({ key: "hold", label: PhoneCall.held ? qsTr("Resume") : qsTr("Hold"), icon: PhoneCall.held ? Icons.play : Icons.pause })
        if (PhoneCall.canEnd) {
            out.push({ key: "volumeUp", label: qsTr("Call volume up"), icon: Icons.volumeUp })
            out.push({ key: "volumeDown", label: qsTr("Call volume down"), icon: Icons.volumeDown })
        }
        return out
    }
    function openMore(fromKeyboard) {
        moreMenu.openAt(moreControl, 0, 48, moreEntries, fromKeyboard)
    }
    // An answered call closes what the ringing one had open, and the other way.
    onRingingChanged: moreMenu.close()
    // The menu sits over the window, not on the page this card is on.
    onVisibleChanged: if (!visible) moreMenu.close()
    readonly property alias menu: moreMenu
    // The narrow column on Calls: everything a little closer.
    readonly property bool tight: width < 420

    // A round toggle with its name under it.
    component Control: Column {
        id: control
        property string iconPath
        property string label
        property bool on: false
        readonly property alias button: controlButton
        signal clicked
        width: card.tight ? 52 : Math.max(56, Math.min(76, controlLabel.implicitWidth))
        spacing: 4
        IconButton {
            id: controlButton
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
            id: controlLabel
            anchors.horizontalCenter: parent.horizontalCenter
            width: Math.min(implicitWidth, control.width)
            role: "caption"
            muted: !control.on
            // The button says it.
            Accessible.ignored: true
            text: control.label
        }
    }

    // Answer, Silence, Decline and End: a pill with its icon and, while the
    // phone rings, its name.
    component CallButton: FocusScope {
        id: pill
        property string iconPath
        property string label
        property bool named: true
        property color fill: Theme.secondaryContainer
        property color ink: Theme.secondaryContainerContent
        signal clicked
        // Its width with its name, shown or not.
        readonly property real namedWidth: pillLabel.implicitWidth + 28 + 36
        implicitWidth: named ? namedWidth : 64
        implicitHeight: named ? 48 : 44
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: pill.label
        Accessible.onPressAction: pill.clicked()
        Keys.onPressed: (event) => {
            if (event.isAutoRepeat)
                return
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                pill.clicked()
                event.accepted = true
            }
        }
        Rectangle {
            id: pillBody
            anchors.fill: parent
            radius: Theme.pill(height)
            color: pill.fill
            scale: pillTap.pressed ? Theme.pressScale : 1
            Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
            Rectangle {
                anchors.fill: parent
                radius: parent.radius
                color: pill.ink
                opacity: pillTap.pressed ? 0.16 : (pillHover.hovered ? 0.08 : 0)
                Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
            }
            Row {
                id: pillRow
                anchors.centerIn: parent
                spacing: 8
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: pill.named ? Theme.iconMd : Theme.iconLg
                    name: pill.iconPath
                    filled: true
                    color: pill.ink
                }
                Txt {
                    id: pillLabel
                    anchors.verticalCenter: parent.verticalCenter
                    visible: pill.named
                    width: Math.min(implicitWidth, Math.max(0, pill.width - 28 - 24))
                    role: "label"
                    color: pill.ink
                    text: pill.label
                }
            }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            radius: pillBody.radius + 3
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(pill)
        }
        HoverHandler { id: pillHover; cursorShape: Theme.controlCursor }
        TapHandler { id: pillTap; onTapped: pill.clicked() }
    }

    Column {
        width: parent.width
        spacing: 14

        Item {
            id: main
            width: parent.width
            readonly property Item controls: card.ringing ? ringRow : callRow
            // Under the name when they don't fit beside it.
            readonly property bool stacked: controls.visible && width < controls.implicitWidth + 16 + 220
            height: stacked ? who.height + 14 + controls.height
                            : Math.max(72, who.height, controls.visible ? controls.height : 0)

            Row {
                id: who
                y: main.stacked ? 0 : Math.round((main.height - height) / 2)
                anchors.left: parent.left
                width: main.stacked || !main.controls.visible ? main.width : main.width - main.controls.width - 16
                spacing: 12
                Avatar {
                    id: avatar
                    anchors.verticalCenter: parent.verticalCenter
                    width: 48; height: 48
                    // A number alone has no letter worth showing.
                    name: PhoneCall.number.length > 0 || PhoneCall.app.length > 0 ? PhoneCall.caller : ""
                    iconPath: PhoneCall.number.length > 0 || PhoneCall.app.length > 0 ? "" : Icons.person
                    photo: PhoneCall.callerPhoto
                    emphasized: true
                }
                Column {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - avatar.width - parent.spacing
                    spacing: 1
                    Txt {
                        objectName: "callHeading"
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        color: PhoneCall.held && !card.ringing ? Theme.warning : Theme.surfaceContentVariant
                        text: card.ringing ? (PhoneCall.silenced ? qsTr("Incoming call · silenced") : qsTr("Incoming call"))
                            : PhoneCall.held ? qsTr("On hold")
                            : PhoneCall.since > 0 ? qsTr("On a call") + " · " + Format.clock((card.now - PhoneCall.since) / 1000)
                            : qsTr("On a call")
                    }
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

            // ---- It rings ----
            Row {
                id: ringRow
                objectName: "callRinging"
                visible: card.ringing && (PhoneCall.canEnd || silenceButton.visible)
                anchors.right: parent.right
                y: main.height - height - (main.stacked ? 0 : Math.round((main.height - height) / 2))
                spacing: 8
                // Too narrow for three names: Silence shows its icon, and
                // Answer and Decline share the rest.
                readonly property bool narrow: main.width < answerButton.namedWidth + silenceButton.namedWidth
                                               + declineButton.namedWidth + spacing * 2
                readonly property real half: (main.width - (silenceButton.visible ? 64 + spacing : 0) - spacing) / 2
                CallButton {
                    id: answerButton
                    width: ringRow.narrow ? Math.min(implicitWidth, ringRow.half) : implicitWidth
                    objectName: "callAnswer"
                    visible: PhoneCall.canEnd
                    iconPath: Icons.call
                    label: qsTr("Answer")
                    fill: Theme.callAccept
                    ink: Theme.callAcceptContent
                    onClicked: PhoneCall.answer()
                }
                // The ring stops here and on the phone; the caller still hears it ring.
                CallButton {
                    id: silenceButton
                    objectName: "callSilence"
                    visible: !PhoneCall.silenced && PhoneCall.app.length === 0
                    named: !ringRow.narrow
                    height: 48
                    iconPath: Icons.soundOff
                    label: qsTr("Silence")
                    onClicked: PhoneCall.silence()
                }
                CallButton {
                    id: declineButton
                    objectName: "callDecline"
                    width: ringRow.narrow ? Math.min(implicitWidth, ringRow.half) : implicitWidth
                    visible: PhoneCall.canEnd
                    iconPath: Icons.callEnd
                    label: qsTr("Decline")
                    fill: Theme.callEnd
                    ink: Theme.callEndContent
                    onClicked: PhoneCall.end()
                }
            }

            // ---- What the phone does on the call ----
            Row {
                id: callRow
                objectName: "callControls"
                // App calls come with no controls of the phone's: On PC stands alone then.
                visible: !card.ringing && (PhoneCall.controls || PhoneCall.callAudioAvailable
                                           || PhoneCall.canEnd || card.moreEntries.length > 0)
                anchors.right: parent.right
                y: main.height - height - (main.stacked ? 0 : Math.round((main.height - height) / 2))
                spacing: card.tight ? 2 : 4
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
                    visible: PhoneCall.controls
                    iconPath: Icons.dialpad
                    label: qsTr("Keypad")
                    on: card.keypad
                    onClicked: card.keypad = !card.keypad
                }
                Control {
                    id: moreControl
                    objectName: "callMore"
                    visible: card.moreEntries.length > 0
                    iconPath: Icons.more
                    label: qsTr("More")
                    onClicked: card.openMore(Theme.focusVisible(moreControl.button))
                }
                Item { width: 4; height: 1; visible: PhoneCall.canEnd }
                CallButton {
                    objectName: "callEnd"
                    visible: PhoneCall.canEnd
                    named: false
                    iconPath: Icons.callEnd
                    label: qsTr("End call")
                    fill: Theme.callEnd
                    ink: Theme.callEndContent
                    onClicked: PhoneCall.end()
                }
            }
        }

        Grid {
            id: keys
            // 1 2 3 from the left in every language, as on a phone.
            LayoutMirroring.enabled: false
            LayoutMirroring.childrenInherit: true
            visible: !card.ringing && PhoneCall.controls && card.keypad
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
                    Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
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
                            if (!event.isAutoRepeat)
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
            objectName: "callElevatedNote"
            width: parent.width
            // An app call (#434) has no mute, speaker or keypad to unlock.
            visible: !card.ringing && !PhoneCall.controls && PhoneCall.canEnd && PhoneCall.app.length === 0
            role: "caption"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("Mute, speaker and keypad need Elevated on the phone (Android 12 or later).")
        }

        Txt {
            objectName: "callAudioKeptNote"
            width: parent.width
            // Why there's no On PC button (#1431).
            visible: !card.ringing && PhoneCall.callAudioKept
            role: "caption"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTr("The call's sound stays on the phone: this phone doesn't let apps reach it.")
        }

        // The output chosen for calls isn't there (#1811): nothing plays aloud unasked.
        Row {
            objectName: "callAudioWaiting"
            visible: !card.ringing && PhoneCall.callAudioWaiting
            width: parent.width
            spacing: 10
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - playHere.width - parent.spacing
                role: "caption"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTranslate("Calls", "Your headset isn't there. The sound is on the phone.")
            }
            Button {
                id: playHere
                objectName: "callPlayHere"
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                text: qsTranslate("Calls", "Play here")
                onClicked: PhoneCall.playCallHere()
            }
        }

        // ---- Bluetooth HFP / PC call audio (Linux only) ----
        Row {
            visible: !card.ringing && PhoneCall.hfpDetail.length > 0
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
    }

    // Over the whole window: the card is one row high.
    ContextMenu {
        id: moreMenu
        objectName: "callMoreMenu"
        parent: card.Window.window ? card.Window.window.contentItem : card
        onChosen: (key) => {
            if (key === "hold") {
                PhoneCall.setHold(!PhoneCall.held)
                return
            }
            PhoneCall.volume(key === "volumeUp")
            // The volume takes a few steps: the menu stays for the next.
            const fromKeyboard = moreMenu.returnFocus !== null
            Qt.callLater(() => { if (card.visible && !card.ringing) card.openMore(fromKeyboard) })
        }
    }
}
