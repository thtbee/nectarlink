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
    readonly property string notOne: qsTr("That isn't a shortcut. Hold Ctrl and Alt, then press a letter.")
    function neededElsewhere(keys) {
        return qsTr("Apps already use %1 for typing or editing. Add Ctrl+Alt to it.").arg(keys)
    }
    on_RefusalChanged: {
        if (_refusal.length > 0 && typeof input.Accessible.announce === "function")
            input.Accessible.announce(_refusal)
    }

    // The keys of `event` as a shortcut, or "" for none (a modifier alone, a
    // key without one, or a key shortcuts can't use).
    function comboOf(event) {
        const mods = []
        if (event.modifiers & Qt.ControlModifier) mods.push("Ctrl")
        if (event.modifiers & Qt.AltModifier) mods.push("Alt")
        if (event.modifiers & Qt.ShiftModifier) mods.push("Shift")
        if (event.modifiers & Qt.MetaModifier) mods.push(Qt.platform.os === "linux" ? "Super" : "Win")
        const key = keyName(event.key)
        return mods.length === 0 || key.length === 0 ? "" : mods.concat([key]).join("+")
    }
    function keyName(key) {
        if (key === Qt.Key_Space)
            return "Space"
        if ((key >= Qt.Key_A && key <= Qt.Key_Z) || (key >= Qt.Key_0 && key <= Qt.Key_9))
            return String.fromCharCode(key)
        if (key >= Qt.Key_F1 && key <= Qt.Key_F12)
            return "F" + (key - Qt.Key_F1 + 1)
        return punctuationKeyName(key)
    }
    // A punctuation key by what it types on a US keyboard without Shift, as
    // the PC's shortcut parser reads it (hotkey_keys.rs): Ctrl+` (#1281), and
    // Ctrl+Shift+` rather than Ctrl+Shift+~. "" for any other key.
    function punctuationKeyName(key) {
        switch (key) {
        case Qt.Key_QuoteLeft: case Qt.Key_AsciiTilde: return "`"
        case Qt.Key_Minus: case Qt.Key_Underscore: return "-"
        case Qt.Key_Equal: case Qt.Key_Plus: return "="
        case Qt.Key_BracketLeft: case Qt.Key_BraceLeft: return "["
        case Qt.Key_BracketRight: case Qt.Key_BraceRight: return "]"
        case Qt.Key_Backslash: case Qt.Key_Bar: return "\\"
        case Qt.Key_Semicolon: case Qt.Key_Colon: return ";"
        case Qt.Key_Apostrophe: case Qt.Key_QuoteDbl: return "'"
        case Qt.Key_Comma: case Qt.Key_Less: return ","
        case Qt.Key_Period: case Qt.Key_Greater: return "."
        case Qt.Key_Slash: case Qt.Key_Question: return "/"
        default: return ""
        }
    }

    // A written shortcut, for one that was pasted: { text, typing }, `text`
    // as this box writes it and `typing` when apps need those keys themselves
    // (hotkey_keys::needed_for_typing). null when it isn't one.
    function parse(spec) {
        const names = { ctrl: "Ctrl", control: "Ctrl", alt: "Alt", shift: "Shift", win: "Win", super: "Win", meta: "Win" }
        const held = {}
        let key = ""
        for (const raw of spec.split("+")) {
            const part = raw.trim()
            const mod = names[part.toLowerCase()]
            if (mod) {
                held[mod] = true
                continue
            }
            if (key.length > 0)
                return null
            if (/^[a-z0-9`\-=\[\]\\;',.\/]$/i.test(part) || /^f([1-9]|1[0-2])$/i.test(part))
                key = part.toUpperCase()
            else if (/^space(bar)?$/i.test(part))
                key = "Space"
            else
                return null
        }
        const mods = ["Ctrl", "Alt", "Shift", "Win"].filter((m) => held[m])
        if (mods.length === 0 || key.length === 0)
            return null
        const plain = key === "Space" || /^[A-Z0-9]$/.test(key)
        const types = plain || key.length === 1
        const text = mods.map((m) => m === "Win" && Qt.platform.os === "linux" ? "Super" : m).concat([key]).join("+")
        return {
            text: text,
            typing: mods.length === 1 && ((mods[0] === "Ctrl" && plain) || (mods[0] === "Shift" && types))
        }
    }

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
        input.text = Qt.binding(() => field.value)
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
            text: field.value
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
