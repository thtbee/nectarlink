// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's Type on phone card: its keys go to the phone while it's on.
HomeCardFrame {
    id: typeOnPhoneCard
    required property Item home

    readonly property var remoteInputFeature: home.feature("mirroring.control")
    readonly property bool inputReady: remoteInputFeature.state === "available"
    readonly property bool canStart: home.online && remoteInputFeature.state !== "unsupported"
    readonly property bool activeHere: Mirror.keyboardDevice === home.deviceId
    // Something was typed since it started. What it was isn't shown: it may be
    // a password, and the phone's own screen shows it where it isn't.
    property bool sent: false
    onActiveHereChanged: if (!activeHere) sent = false
    headerActions: [
        Button {
            id: typeToggleBtn
            anchors.verticalCenter: parent.verticalCenter
            visible: typeOnPhoneCard.canStart
            variant: typeOnPhoneCard.activeHere ? "fill" : "tonal"
            size: "sm"
            text: typeOnPhoneCard.activeHere ? qsTranslate("HomePage", "Stop") : qsTranslate("HomePage", "Start")
            onClicked: {
                if (typeOnPhoneCard.activeHere) {
                    Mirror.stopKeyboard()
                } else {
                    Mirror.toggleKeyboard(home.deviceId)
                    keys.forceActiveFocus()
                }
            }
        }
    ]

    Column {
        width: parent.width
        spacing: 10

        // Medium says what was sent; both say what it waits for.
        Txt {
            width: parent.width
            visible: typeOnPhoneCard.size === "m" || typeOnPhoneCard.activeHere || !home.online
            role: "bodySmall"
            muted: true
            elide: Text.ElideRight
            text: typeOnPhoneCard.activeHere
                ? (typeOnPhoneCard.sent
                    ? qsTranslate("HomePage", "Sent to %1").arg(home.name)
                    : qsTranslate("HomePage", "Tap a text box on the phone, then type"))
                : !home.online ? qsTranslate("HomePage", "When connected")
                : qsTranslate("HomePage", "Keys you type here go to %1").arg(home.name)
        }

        LockChip {
            id: typeLock
            anchors.left: parent.left
            visible: !typeOnPhoneCard.inputReady && label.length > 0
                     && (home.online || typeOnPhoneCard.remoteInputFeature.action !== "updateApp")
            feature: typeOnPhoneCard.remoteInputFeature
            maxWidth: parent.width
        }

        Rectangle {
            id: remoteKeyCapture
            width: parent.width
            height: typeOnPhoneCard.activeHere ? 54 : 0
            visible: height > 0
            clip: true
            // The room is there at once and the box fades in: the cards below move only once.
            opacity: typeOnPhoneCard.activeHere ? 1 : 0
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
            border.width: keys.activeFocus ? 2 : 1
            border.color: keys.activeFocus ? Theme.primary : Theme.outlineVariant
            onVisibleChanged: if (visible) keys.forceActiveFocus()

            // Takes the keys. A text box, so an input method (Chinese,
            // Japanese, Korean, the emoji panel) can write in it: what it
            // finishes goes to the phone, and nothing stays here.
            TextInput {
                id: keys
                objectName: "typeOnPhoneKeys"
                anchors.fill: parent
                opacity: 0
                activeFocusOnTab: typeOnPhoneCard.activeHere
                // Screen readers can find and focus the box the keys go through.
                Accessible.role: Accessible.EditableText
                Accessible.name: qsTranslate("HomePage", "Type on phone")
                Accessible.focusable: true
                onTextEdited: {
                    const written = text
                    if (written.length === 0)
                        return
                    clear()
                    Mirror.keyboardText(home.deviceId, written)
                    typeOnPhoneCard.sent = true
                }
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Escape) {
                        Mirror.stopKeyboard()
                        event.accepted = true
                        return
                    }
                    if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_V) {
                        Mirror.keyboardPaste(home.deviceId)
                        typeOnPhoneCard.sent = true
                        event.accepted = true
                        return
                    }
                    // Enter sends messages (#1191): as in a mirroring window, a plain
                    // Enter presses the app's Send; with Shift or Ctrl, a new line.
                    if (Preferences.enterSends && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                            && !(event.modifiers & Qt.AltModifier)) {
                        if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier)) {
                            Mirror.keyboardText(home.deviceId, "\n")
                            typeOnPhoneCard.sent = true
                        } else {
                            Mirror.keyboardPress(home.deviceId, "send")
                            typeOnPhoneCard.sent = true
                        }
                        event.accepted = true
                        return
                    }
                    let keyName = ""
                    switch (event.key) {
                    case Qt.Key_Return:
                    case Qt.Key_Enter: keyName = "enter"; break
                    case Qt.Key_Backspace: keyName = "backspace"; break
                    case Qt.Key_Delete: keyName = "delete"; break
                    case Qt.Key_Left: keyName = "left"; break
                    case Qt.Key_Right: keyName = "right"; break
                    case Qt.Key_Up: keyName = "up"; break
                    case Qt.Key_Down: keyName = "down"; break
                    case Qt.Key_Tab: keyName = "tab"; break
                    default: break
                    }
                    if (keyName.length > 0) {
                        Mirror.keyboardPress(home.deviceId, keyName)
                        typeOnPhoneCard.sent = true
                        event.accepted = true
                        return
                    }
                    const edit = (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier | Qt.MetaModifier))
                        === Qt.ControlModifier
                        ? ({ [Qt.Key_C]: "copy", [Qt.Key_X]: "cut", [Qt.Key_A]: "select_all" })[event.key] : undefined
                    if (edit !== undefined) {
                        Mirror.keyboardPress(home.deviceId, edit)
                        event.accepted = true
                        return
                    }
                    if (event.text && event.text.length > 0 && event.text.charCodeAt(0) >= 32
                            && (!(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
                                // AltGr (@ on a French keyboard, say) arrives as Ctrl+Alt on Windows.
                                // A plain letter, digit or space with Ctrl+Alt is a shortcut:
                                // Qt gives Ctrl+Alt+2 the text "2" even without AltGr.
                                || ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.AltModifier)
                                    && !/^[A-Za-z0-9 ]$/.test(event.text)))) {
                        Mirror.keyboardText(home.deviceId, event.text)
                        typeOnPhoneCard.sent = true
                        event.accepted = true
                    }
                }
            }

            Row {
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 24
                spacing: 8
                Column {
                    width: parent.width - pasteBtn.width - 8
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        weight: 600
                        elide: Text.ElideRight
                        color: keys.activeFocus ? Theme.primary : Theme.surfaceContent
                        text: keys.preeditText.length > 0 ? keys.preeditText : keys.activeFocus
                            ? qsTranslate("HomePage", "Type here: keys go to %1").arg(home.name)
                            : qsTranslate("HomePage", "Click to focus keyboard")
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        muted: true
                        elide: Text.ElideRight
                        text: qsTranslate("HomePage", "%1 pastes · Esc stops").arg(Format.keys("Ctrl+V"))
                    }
                }
                Button {
                    id: pasteBtn
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "outline"
                    size: "sm"
                    iconPath: Icons.clipboard
                    text: qsTranslate("HomePage", "Paste")
                    onClicked: {
                        Mirror.keyboardPaste(home.deviceId)
                        typeOnPhoneCard.sent = true
                        keys.forceActiveFocus()
                    }
                }
            }
            TapHandler {
                onTapped: keys.forceActiveFocus()
            }
        }
    }
}
