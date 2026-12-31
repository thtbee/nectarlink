// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Records a global shortcut: click the box (or Tab to it) and press the keys.
// Backspace turns the shortcut off. Ctrl+A, C, X and V work on the box itself,
// so a shortcut can be copied from one to another. Reset shows beside it once
// it isn't `fallback`.
//
// What it shows is `value`; handle `recorded` to save a new one. `problem`
// says why the last keys weren't taken, or why the saved ones don't work.
Row {
    id: field
    // "Ctrl+Alt+S", as the PC's parser reads it (hotkey_keys.rs), or "" for off.
    property string value
    property string fallback
    // What the shortcut does, for screen readers.
    property string label
    // The app's other shortcuts: [{ name, keys }].
    property var others: []
    signal recorded(string keys)

    readonly property string problem: {
        if (_refusal.length > 0)
            return _refusal
        const keys = value.trim()
        if (keys.length === 0 || keys.toLowerCase() === "none")
            return ""
        const spec = parse(keys)
        if (spec === null)
            return Qt.platform.os === "windows" ? notOne : ""
        if (spec.typing)
            return neededElsewhere(spec.text)
        const twin = others.find((o) => { const p = parse(o.keys); return p !== null && p.text === spec.text })
        if (twin)
            return qsTr("%1 has the same shortcut, so only one of them works.").arg(twin.name)
        if (Preferences.takenHotkeys.split("\n").indexOf(keys) >= 0)
            return qsTr("Another app uses this shortcut. Pick a different one.")
        return ""
    }

    property string _refusal
    readonly property string notOne: onMac ? qsTr("That isn't a shortcut. Hold Command and Option, then press a letter.")
        : qsTr("That isn't a shortcut. Hold Ctrl and Alt, then press a letter.")
    function neededElsewhere(keys) {
        return onMac ? qsTr("Apps already use %1 for typing or editing. Add Command and Option to it.").arg(Format.macKeys(keys))
            : qsTr("Apps already use %1 for typing or editing. Add Ctrl+Alt to it.").arg(keys)
    }
    // A Mac's box has its own signs for the keys; `value` stays as the parser reads it.
    property bool onMac: Qt.platform.os === "osx"
    readonly property string written: onMac ? Format.macKeys(value) : value
    on_RefusalChanged: {
        if (_refusal.length > 0 && typeof input.Accessible.announce === "function")
            input.Accessible.announce(_refusal)
    }

    // How a shortcut is written and read is in Format: the mirror window reads its own the same way.
    function comboOf(event) { return Format.comboOf(event) }
    function parse(spec) { return Format.parseKeys(spec) }

    // Saves `keys` if they can be a shortcut, or says why not and keeps the old one.
    function take(keys) {
        const wanted = keys.trim()
        const spec = wanted.length > 0 ? parse(wanted) : null
        if (wanted.length > 0 && spec === null)
            _refusal = notOne
        else if (spec !== null && spec.typing)
            _refusal = neededElsewhere(spec.text)
        else {
            _refusal = ""
            const next = spec !== null ? spec.text : ""
            if (next !== value)
                recorded(next)
        }
        input.text = Qt.binding(() => field.written)
    }

    spacing: 6

    IconButton {
        anchors.verticalCenter: parent.verticalCenter
        visible: field.value !== field.fallback
        compact: true
        iconPath: Icons.undo
        label: qsTranslate("SettingsPage", "Reset")
        onClicked: field.take(field.fallback)
    }
    Rectangle {
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(124, Math.min(200, Math.ceil(input.contentWidth) + 20))
        height: 32
        radius: Theme.radiusSm
        color: Theme.surfaceContainerHighest
        border.width: input.activeFocus ? 2 : 1
        border.color: input.activeFocus ? Theme.primary
            : (field.problem.length > 0 ? Theme.warning : Theme.outlineVariant)
        TextInput {
            id: input
            objectName: "hotkeyInput"
            anchors.fill: parent
            anchors.leftMargin: 8
            anchors.rightMargin: 8
            verticalAlignment: TextInput.AlignVCenter
            horizontalAlignment: TextInput.AlignHCenter
            activeFocusOnTab: true
            selectByMouse: true
            font.family: Theme.fontUi
            font.variableAxes: Theme.fieldAxes
            font.pixelSize: Theme.textPx(12)
            renderType: Theme.textRenderType
            color: Theme.surfaceContent
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.primaryContainerContent
            clip: true
            text: field.written
            Accessible.name: field.label
            Accessible.description: field.problem || (noKey.visible ? noKey.text : "")
            // Pasted, cut, or typed with an input method.
            onTextEdited: field.take(text)
            onActiveFocusChanged: if (!activeFocus) field._refusal = ""
            Keys.onPressed: (event) => {
                switch (event.key) {
                // To leave the box, or to move in it.
                case Qt.Key_Tab: case Qt.Key_Backtab: case Qt.Key_Escape:
                case Qt.Key_Return: case Qt.Key_Enter:
                case Qt.Key_Left: case Qt.Key_Right: case Qt.Key_Up: case Qt.Key_Down:
                case Qt.Key_Home: case Qt.Key_End: case Qt.Key_PageUp: case Qt.Key_PageDown:
                // Not a key yet.
                case Qt.Key_Control: case Qt.Key_Shift: case Qt.Key_Alt: case Qt.Key_AltGr:
                case Qt.Key_Meta: case Qt.Key_Super_L: case Qt.Key_Super_R: case Qt.Key_unknown:
                    return
                case Qt.Key_Backspace: case Qt.Key_Delete:
                    event.accepted = true
                    field.take("")
                    return
                }
                if (event.modifiers === Qt.ControlModifier) {
                    if (event.key === Qt.Key_A || event.key === Qt.Key_C)
                        return
                    if (event.key === Qt.Key_X || event.key === Qt.Key_V) {
                        // The whole shortcut: half of one is nothing.
                        selectAll()
                        return
                    }
                }
                event.accepted = true
                field.take(field.comboOf(event) || "?")
            }
        }
        Txt {
            id: noKey
            objectName: "hotkeyNone"
            anchors.centerIn: parent
            visible: Theme.hintShown(input)
            text: qsTranslate("DesktopShortcutRows", "No key")
            role: "caption"
            muted: true
            Accessible.ignored: true
        }
    }
}
