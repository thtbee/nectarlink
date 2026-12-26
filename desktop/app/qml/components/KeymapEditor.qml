// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Sets up a key mapping on the phone's picture (#739). Right-click adds a
// tap or a joystick; drag moves one; click one, then press the key (or
// mouse button) for it. All of it works from the keyboard too: Tab picks
// an item, the arrows nudge it, Enter waits for its key, Delete removes
// it, Ctrl+Z undoes, the menu key adds. Nothing is saved until Done, and
// Esc or Cancel asks before throwing changes away.
FocusScope {
    id: editor
    // Where the picture is, in this item.
    property rect picture: Qt.rect(0, 0, width, height)
    // The physical key of the key event being handled (VideoView.nativeKey).
    property var nativeKey: function () { return -1 }

    property string name: ""
    property string orientation: "portrait"
    property string switchKey: "Backquote"
    property string switchLabel: "`"
    // [{ type: "tap", key, label, x, y } | { type: "joystick", x, y, r, keys, labels }]
    property var items: []
    property int selected: -1
    // What waits for a key: "" (nothing), "tap", or one of a joystick's
    // directions ("up", "left", "down", "right"), in that order.
    property string waiting: ""
    // A key that couldn't be used, said in the bar until the next key.
    property string refusal: ""
    property var undoStack: []
    // The profile as begin() got it, to tell whether there's anything to lose.
    property string startedAs: ""
    // Asking before unsaved changes are thrown away (Esc or Cancel).
    property bool confirmingDiscard: false

    readonly property var directions: ["up", "left", "down", "right"]
    readonly property string help: refusal.length > 0 ? refusal
        : waiting === "tap" ? qsTr("Press a key or mouse button for this tap. Esc cancels.")
        : waiting === "up" ? qsTr("Press a key for up. Esc cancels.")
        : waiting === "left" ? qsTr("Press a key for left. Esc cancels.")
        : waiting === "down" ? qsTr("Press a key for down. Esc cancels.")
        : waiting === "right" ? qsTr("Press a key for right. Esc cancels.")
        : qsTr("Right-click the picture to add. Drag to move. Click an item, then press a key to set it.")

    signal saved(string json)
    signal cancelled()

    // Starts editing the profile Keymap.state describes.
    function begin(state) {
        name = state.name || ""
        orientation = state.orientation || "portrait"
        switchKey = state.switchKey || "Backquote"
        switchLabel = state.switchLabel || "`"
        items = JSON.parse(JSON.stringify(state.items || []))
        selected = -1
        waiting = ""
        refusal = ""
        undoStack = []
        confirmingDiscard = false
        startedAs = profileJson()
        takeKeys()
    }

    // The keyboard to the items, not the name box or a button (which keep
    // their focus in this scope otherwise, hidden or not).
    function takeKeys() {
        for (const control of [nameInput, doneBtn, cancelBtn, discardBtn, keepEditingBtn])
            control.focus = false
        forceActiveFocus()
    }

    function clamp(v) { return Math.max(0, Math.min(1, v)) }

    function snapshot() {
        undoStack = undoStack.concat([JSON.stringify(items)]).slice(-50)
    }
    function undo() {
        if (undoStack.length === 0)
            return
        items = JSON.parse(undoStack[undoStack.length - 1])
        undoStack = undoStack.slice(0, -1)
        selected = Math.min(selected, items.length - 1)
        waiting = ""
    }
    function change(index, fields) {
        snapshot()
        const next = items.slice()
        next[index] = Object.assign({}, next[index], fields)
        items = next
    }

    function addTap(x, y) {
        if (items.length >= 64)
            return
        snapshot()
        items = items.concat([{ type: "tap", key: "", label: "", x: clamp(x), y: clamp(y) }])
        selected = items.length - 1
        waiting = "tap"
        refusal = ""
    }
    function addJoystick(x, y) {
        if (items.length >= 64)
            return
        snapshot()
        const keys = { up: "KeyW", left: "KeyA", down: "KeyS", right: "KeyD" }
        const labels = {}
        for (const d of directions)
            labels[d] = Keymap.label(keys[d])
        // WASD goes to the new joystick, from anything that had those keys.
        const next = items.map(it => unbound(it, Object.values(keys)))
        next.push({ type: "joystick", x: clamp(x), y: clamp(y), r: 0.08, keys: keys, labels: labels })
        items = next
        selected = items.length - 1
        waiting = ""
        refusal = ""
    }
    function removeSelected() {
        if (selected < 0 || selected >= items.length)
            return
        snapshot()
        const next = items.slice()
        next.splice(selected, 1)
        items = next
        selected = Math.min(selected, items.length - 1)
        waiting = ""
    }
    function nudge(dx, dy) {
        if (selected < 0)
            return
        const it = items[selected]
        change(selected, { x: clamp(it.x + dx), y: clamp(it.y + dy) })
    }
    function step(by) {
        if (items.length === 0)
            return
        selected = selected < 0 ? (by > 0 ? 0 : items.length - 1) : (selected + by + items.length) % items.length
        waiting = ""
        refusal = ""
    }
    function startWait() {
        if (selected < 0)
            return
        refusal = ""
        waiting = items[selected].type === "joystick" ? "up" : "tap"
    }

    // `it` without the keys in `names`.
    function unbound(it, names) {
        if (it.type === "tap")
            return names.indexOf(it.key) >= 0 ? Object.assign({}, it, { key: "", label: "" }) : it
        const keys = Object.assign({}, it.keys)
        const labels = Object.assign({}, it.labels)
        for (const d of directions) {
            if (names.indexOf(keys[d]) >= 0) {
                keys[d] = ""
                labels[d] = ""
            }
        }
        return Object.assign({}, it, { keys: keys, labels: labels })
    }

    // The key or button `key` (a physical name) for what waits; `text` is
    // what it typed. A key drives one thing: any other item lets go of it.
    function bind(key, text) {
        if (waiting === "" || selected < 0 || key.length === 0)
            return false
        if (key === switchKey) {
            refusal = qsTr("%1 turns key mapping on and off. Pick another key.").arg(switchLabel)
            return false
        }
        if (waiting !== "tap" && key.startsWith("Mouse")) {
            refusal = qsTr("A joystick takes keys, not mouse buttons. Pick a key.")
            return false
        }
        Keymap.learnKeyCap(key, text || "")
        const label = Keymap.label(key)
        snapshot()
        const next = items.map((it, i) => i === selected ? it : unbound(it, [key]))
        const it = unbound(next[selected], [key])
        if (waiting === "tap") {
            next[selected] = Object.assign({}, it, { key: key, label: label })
            waiting = ""
        } else {
            const keys = Object.assign({}, it.keys)
            const labels = Object.assign({}, it.labels)
            keys[waiting] = key
            labels[waiting] = label
            next[selected] = Object.assign({}, it, { keys: keys, labels: labels })
            const at = directions.indexOf(waiting)
            waiting = at < directions.length - 1 ? directions[at + 1] : ""
        }
        refusal = ""
        items = next
        return true
    }
    function bindButton(button) {
        return bind(Keymap.buttonName(button), "")
    }

    // The profile file's text, as Keymap.save takes it.
    function profileJson() {
        return JSON.stringify({
            format: 1,
            name: name.trim(),
            orientation: orientation,
            switch_key: switchKey,
            items: items.map(it => it.type === "tap"
                ? { type: "tap", key: it.key, x: it.x, y: it.y }
                : { type: "joystick", x: it.x, y: it.y, r: it.r, keys: it.keys })
        })
    }
    // From the keyboard (F2): the profile's name, its text selected.
    function editName() {
        nameInput.forceActiveFocus()
        nameInput.selectAll()
    }
    readonly property bool editingName: nameInput.activeFocus

    function hasChanges() {
        return profileJson() !== startedAs
    }

    // Esc or Cancel: closes straight away with nothing to lose, and asks
    // first otherwise.
    function requestCancel() {
        if (!hasChanges()) {
            cancelled()
            return
        }
        waiting = ""
        refusal = ""
        confirmingDiscard = true
        keepEditingBtn.forceActiveFocus()
    }
    function keepEditing() {
        confirmingDiscard = false
        takeKeys()
    }
    function discard() {
        confirmingDiscard = false
        cancelled()
    }

    function finish() {
        if (name.trim().length === 0) {
            nameInput.forceActiveFocus()
            refusal = qsTr("Give the profile a name.")
            return
        }
        saved(profileJson())
    }

    // The add menu, at a point in this item.
    property point addAt: Qt.point(0, 0)
    function openAdd(x, y) {
        addAt = Qt.point(x, y)
        addMenu.openAt(editor, x, y, [
            { key: "tap", label: qsTr("Add tap here"), icon: Icons.plus },
            { key: "joystick", label: qsTr("Add joystick here"), icon: Icons.gamepad }
        ])
    }

    Keys.onPressed: (event) => {
        // The discard prompt keeps the keyboard: its buttons take Tab
        // (between the two), Enter and Space; Esc keeps editing.
        if (confirmingDiscard) {
            if (event.key === Qt.Key_Escape)
                keepEditing()
            event.accepted = true
            return
        }
        // Ctrl+S is Done, F2 the name and Esc with nothing selected Cancel,
        // so the editor can be finished from the keyboard too.
        const save = event.key === Qt.Key_S && (event.modifiers & Qt.ControlModifier)
        if (nameInput.activeFocus) {
            if (save) {
                finish()
                event.accepted = true
            } else if (event.key === Qt.Key_Escape || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                editor.takeKeys()
                event.accepted = true
            }
            return
        }
        event.accepted = true
        if (waiting !== "") {
            if (event.key === Qt.Key_Escape)
                waiting = ""
            else if (!event.isAutoRepeat)
                bind(Keymap.keyName(nativeKey()), event.text)
            return
        }
        refusal = ""
        const by = (event.modifiers & Qt.ShiftModifier) ? 0.05 : 0.01
        // Ctrl and an arrow: the joystick's size.
        const grow = event.key === Qt.Key_Right || event.key === Qt.Key_Up ? by
            : event.key === Qt.Key_Left || event.key === Qt.Key_Down ? -by : 0
        if ((event.modifiers & Qt.ControlModifier) && grow !== 0 && selected >= 0 && items[selected].type === "joystick") {
            change(selected, { r: Math.max(0.02, Math.min(0.5, items[selected].r + grow)) })
            return
        }
        if (event.key === Qt.Key_Tab)
            step(1)
        else if (event.key === Qt.Key_Backtab)
            step(-1)
        else if (event.key === Qt.Key_Left)
            nudge(-by, 0)
        else if (event.key === Qt.Key_Right)
            nudge(by, 0)
        else if (event.key === Qt.Key_Up)
            nudge(0, -by)
        else if (event.key === Qt.Key_Down)
            nudge(0, by)
        else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
            startWait()
        else if (event.key === Qt.Key_Delete || event.key === Qt.Key_Backspace)
            removeSelected()
        else if (event.key === Qt.Key_Z && (event.modifiers & Qt.ControlModifier))
            undo()
        else if (save)
            finish()
        else if (event.key === Qt.Key_F2)
            editName()
        else if (event.key === Qt.Key_Escape) {
            if (selected >= 0)
                selected = -1
            else
                requestCancel()
        }
        else if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
            const it = selected >= 0 ? items[selected] : null
            openAdd(picture.x + (it ? it.x : 0.5) * picture.width, picture.y + (it ? it.y : 0.5) * picture.height)
        } else
            event.accepted = false
    }

    // The live picture, a little dimmed.
    Rectangle {
        x: editor.picture.x
        y: editor.picture.y
        width: editor.picture.width
        height: editor.picture.height
        color: Qt.rgba(0, 0, 0, 0.2)
    }

    // Clicks on the picture between items: add, pick nothing, or a mouse
    // button for what waits.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton | Qt.BackButton | Qt.ForwardButton
        onPressed: (mouse) => {
            editor.takeKeys()
            if (editor.waiting !== "" && mouse.button !== Qt.LeftButton) {
                editor.bindButton(mouse.button)
                return
            }
            editor.waiting = ""
            editor.refusal = ""
            const inside = mouse.x >= editor.picture.x && mouse.x <= editor.picture.x + editor.picture.width
                && mouse.y >= editor.picture.y && mouse.y <= editor.picture.y + editor.picture.height
            if (mouse.button === Qt.RightButton && inside)
                editor.openAdd(mouse.x, mouse.y)
            else
                editor.selected = -1
        }
    }

    Repeater {
        model: editor.items
        delegate: Item {
            id: spot
            required property var modelData
            required property int index
            readonly property bool stick: modelData.type === "joystick"
            readonly property bool chosen: editor.selected === index
            // While dragged: where it is now, before the move is kept.
            property real dragX: -1
            property real dragY: -1
            readonly property real fx: dragX >= 0 ? dragX : modelData.x
            readonly property real fy: dragY >= 0 ? dragY : modelData.y
            // Its size while the edge is dragged, or -1.
            property real dragR: -1
            readonly property real reach: stick ? (dragR > 0 ? dragR : modelData.r) * editor.picture.width : 0
            readonly property real size: stick ? Math.max(44, reach * 2) : 44
            x: editor.picture.x + fx * editor.picture.width - width / 2
            y: editor.picture.y + fy * editor.picture.height - height / 2
            width: size
            height: size
            z: chosen ? 2 : 1

            Accessible.role: Accessible.Button
            Accessible.name: stick
                ? Theme.formatArgs(qsTr("Joystick, keys %1, %2, %3, %4, %5% across, %6% down"), [
                    modelData.labels.up || qsTr("not set"), modelData.labels.left || qsTr("not set"),
                    modelData.labels.down || qsTr("not set"), modelData.labels.right || qsTr("not set"),
                    Math.round(modelData.x * 100), Math.round(modelData.y * 100)])
                : Theme.formatArgs(qsTr("Tap, key %1, %2% across, %3% down"), [
                    modelData.label || qsTr("not set"), Math.round(modelData.x * 100), Math.round(modelData.y * 100)])
            Accessible.selected: chosen
            Accessible.onPressAction: { editor.selected = index; editor.startWait() }

            Rectangle {
                anchors.fill: parent
                radius: width / 2
                color: spot.stick ? Qt.rgba(1, 1, 1, 0.08) : Qt.rgba(0, 0, 0, 0.55)
                border.width: spot.chosen ? 2 : 1
                border.color: spot.chosen ? Theme.primary : Qt.rgba(1, 1, 1, 0.7)
            }
            // A tap's key, or a joystick's four around its middle.
            Txt {
                visible: !spot.stick
                anchors.centerIn: parent
                width: parent.width - 6
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                role: "label"
                color: "white"
                text: editor.waiting === "tap" && spot.chosen ? "…" : (spot.modelData.label || "?")
            }
            Repeater {
                model: spot.stick ? [
                    { key: "up", dx: 0, dy: -1 }, { key: "left", dx: -1, dy: 0 },
                    { key: "down", dx: 0, dy: 1 }, { key: "right", dx: 1, dy: 0 }
                ] : []
                delegate: Rectangle {
                    required property var modelData
                    readonly property bool asking: spot.chosen && editor.waiting === modelData.key
                    x: spot.width / 2 + modelData.dx * (spot.width / 2 - 16) - width / 2
                    y: spot.height / 2 + modelData.dy * (spot.height / 2 - 16) - height / 2
                    width: Math.max(24, dirText.implicitWidth + 10)
                    height: 24
                    radius: 12
                    color: asking ? Theme.primary : Qt.rgba(0, 0, 0, 0.55)
                    Txt {
                        id: dirText
                        anchors.centerIn: parent
                        role: "caption"
                        color: parent.asking ? Theme.primaryContent : "white"
                        text: parent.asking ? "…" : ((spot.modelData.labels || {})[parent.modelData.key] || "?")
                    }
                }
            }
            Rectangle {
                visible: spot.stick
                anchors.centerIn: parent
                width: 10
                height: 10
                radius: 5
                color: "white"
            }

            // Press to pick; drag to move; a click without a drag waits for its key.
            MouseArea {
                id: grab
                anchors.fill: parent
                acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton | Qt.BackButton | Qt.ForwardButton
                cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                property point start
                property bool moved: false
                onPressed: (mouse) => {
                    editor.takeKeys()
                    if (editor.waiting !== "" && mouse.button !== Qt.LeftButton) {
                        editor.bindButton(mouse.button)
                        return
                    }
                    if (mouse.button === Qt.RightButton) {
                        const p = mapToItem(editor, mouse.x, mouse.y)
                        editor.openAdd(p.x, p.y)
                        return
                    }
                    editor.waiting = ""
                    editor.refusal = ""
                    editor.selected = spot.index
                    start = mapToItem(editor, mouse.x, mouse.y)
                    moved = false
                }
                onPositionChanged: (mouse) => {
                    if (!(pressedButtons & Qt.LeftButton))
                        return
                    const p = mapToItem(editor, mouse.x, mouse.y)
                    if (!moved && Math.abs(p.x - start.x) + Math.abs(p.y - start.y) < 4)
                        return
                    moved = true
                    spot.dragX = editor.clamp((p.x - editor.picture.x) / Math.max(1, editor.picture.width))
                    spot.dragY = editor.clamp((p.y - editor.picture.y) / Math.max(1, editor.picture.height))
                }
                onReleased: (mouse) => {
                    if (mouse.button !== Qt.LeftButton)
                        return
                    if (moved) {
                        const x = spot.dragX, y = spot.dragY
                        spot.dragX = -1
                        spot.dragY = -1
                        editor.change(spot.index, { x: x, y: y })
                    } else {
                        editor.startWait()
                    }
                }
                onCanceled: {
                    spot.dragX = -1
                    spot.dragY = -1
                }
            }

            // A joystick's edge: drag it to make the stick bigger or smaller.
            Rectangle {
                visible: spot.stick && spot.chosen
                x: parent.width - width / 2
                y: parent.height / 2 - height / 2
                width: 16
                height: 16
                radius: 8
                color: Theme.primary
                border.width: 2
                border.color: "white"
                Accessible.role: Accessible.Grip
                Accessible.name: qsTr("Drag to resize the joystick, or press Ctrl and an arrow key")
                MouseArea {
                    anchors.fill: parent
                    anchors.margins: -6
                    cursorShape: Qt.SizeHorCursor
                    onPositionChanged: (mouse) => {
                        const p = mapToItem(spot, mouse.x, mouse.y)
                        const centre = Qt.point(spot.width / 2, spot.height / 2)
                        const d = Math.sqrt(Math.pow(p.x - centre.x, 2) + Math.pow(p.y - centre.y, 2))
                        spot.dragR = Math.max(0.02, Math.min(0.5, d / Math.max(1, editor.picture.width)))
                    }
                    onReleased: {
                        const r = spot.dragR
                        spot.dragR = -1
                        if (r > 0)
                            editor.change(spot.index, { r: r })
                    }
                    onCanceled: spot.dragR = -1
                }
            }
        }
    }

    // The bar along the top: what to do, the profile's name, Done and Cancel.
    Rectangle {
        id: bar
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 8
        height: barColumn.implicitHeight + 16
        radius: Theme.radiusMd
        color: Qt.rgba(0, 0, 0, 0.78)

        Column {
            id: barColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 8
            spacing: 8

            Txt {
                id: helpText
                width: parent.width
                wrapMode: Text.WordWrap
                role: "bodySmall"
                color: "white"
                text: editor.help
                Accessible.role: Accessible.StaticText
                Accessible.name: text
                onTextChanged: if (typeof Accessible.announce === "function" && editor.visible) Accessible.announce(editor.help)
            }
            Row {
                width: parent.width
                spacing: 8
                Rectangle {
                    width: parent.width - doneBtn.width - cancelBtn.width - 2 * parent.spacing
                    height: 32
                    radius: Theme.radiusSm
                    color: Qt.rgba(1, 1, 1, 0.1)
                    border.width: nameInput.activeFocus ? 2 : 0
                    border.color: Theme.primary
                    Field {
                        id: nameInput
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        verticalAlignment: TextInput.AlignVCenter
                        color: "white"
                        selectionColor: Theme.primary
                        maximumLength: 64
                        text: editor.name
                        onTextEdited: editor.name = text
                        activeFocusOnTab: false
                        Accessible.role: Accessible.EditableText
                        Accessible.name: qsTr("Profile name")
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
                            visible: Theme.hintShown(nameInput)
                            role: "bodySmall"
                            color: Qt.rgba(1, 1, 1, 0.5)
                            text: qsTr("Profile name")
                        }
                    }
                }
                Button {
                    id: doneBtn
                    size: "sm"
                    text: qsTr("Done")
                    onClicked: editor.finish()
                }
                Button {
                    id: cancelBtn
                    size: "sm"
                    variant: "tonal"
                    text: qsTr("Cancel")
                    onClicked: editor.requestCancel()
                }
            }
        }
    }

    // Discard changes? Over the whole editor, which it keeps from the mouse.
    Rectangle {
        anchors.fill: parent
        visible: editor.confirmingDiscard
        z: 50
        color: Qt.rgba(0, 0, 0, 0.5)
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onWheel: (wheel) => wheel.accepted = true
        }
        Rectangle {
            anchors.centerIn: parent
            width: Math.min(parent.width - 32, 320)
            height: discardColumn.implicitHeight + 32
            radius: Theme.radiusLg
            color: Qt.rgba(0.1, 0.1, 0.1, 0.96)
            border.width: 1
            border.color: Qt.rgba(1, 1, 1, 0.12)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: discardText.text
            Column {
                id: discardColumn
                anchors.fill: parent
                anchors.margins: 16
                spacing: 16
                Txt {
                    id: discardText
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "body"
                    color: "white"
                    text: qsTr("Discard changes?")
                }
                Row {
                    anchors.right: parent.right
                    spacing: 8
                    Button {
                        id: discardBtn
                        objectName: "discardButton"
                        size: "sm"
                        variant: "tonal"
                        text: qsTr("Discard")
                        KeyNavigation.tab: keepEditingBtn
                        KeyNavigation.backtab: keepEditingBtn
                        onClicked: editor.discard()
                    }
                    Button {
                        id: keepEditingBtn
                        objectName: "keepEditingButton"
                        size: "sm"
                        text: qsTr("Keep editing")
                        KeyNavigation.tab: discardBtn
                        KeyNavigation.backtab: discardBtn
                        onClicked: editor.keepEditing()
                    }
                }
            }
        }
    }

    ContextMenu {
        id: addMenu
        onChosen: (key) => {
            const p = editor.addAt
            const x = (p.x - editor.picture.x) / Math.max(1, editor.picture.width)
            const y = (p.y - editor.picture.y) / Math.max(1, editor.picture.height)
            if (key === "tap")
                editor.addTap(x, y)
            else
                editor.addJoystick(x, y)
            editor.takeKeys()
        }
    }
}
