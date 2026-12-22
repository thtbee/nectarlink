// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The key of a Deck shortcut: click it (or press Space on it) and press the
// keys, such as Ctrl+Shift+T. Keys that can't be pressed here (Win+… belongs
// to the system) are typed by name behind the pencil.
FocusScope {
    id: field
    // The key's name, as the Deck saves it ("c", "f5", "page_up").
    property string key
    property bool ctrl: false
    property bool alt: false
    property bool shift: false
    property bool win: false
    // Pressed: the key and what was held with it.
    signal pressed(string key, bool ctrl, bool alt, bool shift, bool win)
    // Typed by name.
    signal typed(string key)

    property bool typing: false
    property bool listening: false

    implicitHeight: 40

    // Qt's key as the Deck names it, or "" for one it can't press.
    function keyName(k) {
        if (k >= Qt.Key_A && k <= Qt.Key_Z)
            return String.fromCharCode(k).toLowerCase()
        if (k >= Qt.Key_0 && k <= Qt.Key_9)
            return String.fromCharCode(k)
        if (k >= Qt.Key_F1 && k <= Qt.Key_F12)
            return "f" + (k - Qt.Key_F1 + 1)
        switch (k) {
        case Qt.Key_Return:
        case Qt.Key_Enter: return "enter"
        case Qt.Key_Backspace: return "backspace"
        case Qt.Key_Tab:
        case Qt.Key_Backtab: return "tab"
        case Qt.Key_Space: return "space"
        case Qt.Key_Delete: return "delete"
        case Qt.Key_Insert: return "insert"
        case Qt.Key_Up: return "up"
        case Qt.Key_Down: return "down"
        case Qt.Key_Left: return "left"
        case Qt.Key_Right: return "right"
        case Qt.Key_Home: return "home"
        case Qt.Key_End: return "end"
        case Qt.Key_PageUp: return "page_up"
        case Qt.Key_PageDown: return "page_down"
        }
        return ""
    }
    readonly property string shownKeys: {
        const parts = []
        if (ctrl) parts.push(qsTranslate("DeckPage", "Ctrl"))
        if (alt) parts.push(qsTranslate("DeckPage", "Alt"))
        if (shift) parts.push(qsTranslate("DeckPage", "Shift"))
        if (win) parts.push(Qt.platform.os === "linux" ? qsTranslate("DeckPage", "Super") : qsTranslate("DeckPage", "Win"))
        if (key.length > 0)
            parts.push(key.length === 1 || /^f\d+$/.test(key) ? key.toUpperCase()
                       : key.charAt(0).toUpperCase() + key.slice(1).replace(/_/g, " "))
        return parts.join(" + ")
    }
    function listen() {
        listening = true
        box.forceActiveFocus(Qt.TabFocusReason)
    }

    Rectangle {
        id: box
        objectName: "deckKeyBox"
        visible: !field.typing
        anchors.left: parent.left
        anchors.right: typeButton.left
        anchors.rightMargin: 8
        height: parent.height
        radius: Theme.radiusSm
        color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
        border.width: field.listening || Theme.focusVisible(box) ? 2 : 1
        border.color: field.listening || Theme.focusVisible(box) ? Theme.primary : Theme.outlineVariant
        activeFocusOnTab: true
        onActiveFocusChanged: if (!activeFocus) field.listening = false
        Accessible.role: Accessible.Button
        Accessible.name: qsTranslate("DeckPage", "Shortcut: %1").arg(field.shownKeys)
        Accessible.description: qsTranslate("DeckPage", "Press to record new keys")
        Accessible.onPressAction: field.listen()
        // Every key is the shortcut's while it listens, Tab and Escape's
        // neighbours too; Escape itself stops.
        Keys.onShortcutOverride: (event) => event.accepted = field.listening
        Keys.onPressed: (event) => {
            if (!field.listening) {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                    field.listen()
                    event.accepted = true
                }
                return
            }
            event.accepted = true
            if (event.key === Qt.Key_Escape) {
                field.listening = false
                return
            }
            const name = field.keyName(event.key)
            if (name.length === 0)
                return
            field.listening = false
            field.pressed(name, (event.modifiers & Qt.ControlModifier) !== 0, (event.modifiers & Qt.AltModifier) !== 0,
                          (event.modifiers & Qt.ShiftModifier) !== 0, (event.modifiers & Qt.MetaModifier) !== 0)
        }
        Txt {
            anchors.left: parent.left
            anchors.leftMargin: 12
            anchors.right: parent.right
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            role: "body"
            weight: field.listening ? 400 : 600
            muted: field.listening
            text: field.listening ? qsTranslate("DeckPage", "Press the keys…") : field.shownKeys
            Accessible.ignored: true
        }
        HoverHandler { cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: field.listen() }
    }
    Rectangle {
        visible: field.typing
        anchors.fill: box
        radius: Theme.radiusSm
        color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
        border.width: input.activeFocus ? 2 : 1
        border.color: input.activeFocus ? Theme.primary : Theme.outlineVariant
        TextInput {
            id: input
            objectName: "deckKeyInput"
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            verticalAlignment: TextInput.AlignVCenter
            clip: true
            color: Theme.surfaceContent
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.primaryContainerContent
            font.family: Theme.fontMono
            font.pixelSize: Theme.textPx(13)
            renderType: Theme.textRenderType
            text: field.key
            onTextEdited: field.typed(text)
            Accessible.name: qsTranslate("DeckPage", "Key (e.g. c, v, z, f5, tab, enter, space, escape, up, down):")
        }
    }
    IconButton {
        id: typeButton
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        iconPath: field.typing ? Icons.keyboard : Icons.edit
        label: field.typing ? qsTranslate("DeckPage", "Press the keys instead") : qsTranslate("DeckPage", "Type the key's name")
        onClicked: {
            field.typing = !field.typing
            if (field.typing)
                input.forceActiveFocus(Qt.TabFocusReason)
        }
    }
}
