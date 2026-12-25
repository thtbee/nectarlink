// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The mirror toolbar's menu: More (the buttons the row leaves out), the
// layouts, and key mapping's choices.
Item {
    id: toolbarMenu
    required property Window win
    required property Item video
    required property Timer toolbarWakeTimer
    required property FilePicker keymapImport
    required property FilePicker keymapExport
    required property Item saveShotBtn
    required property Item dragOutBtn
    required property Item darkBtn
    required property Item flexibleBtn
    required property Item stayAwakeBtn
    required property Item screenOffBtn
    required property Item rotateBtn
    required property Item lockBtn
    required property Item pinBtn
    required property Item hideToolbarBtn
    required property Item soundBtn

    property bool opened: false
    // More: the left-out buttons above the layouts.
    property bool withActions: false
    // Keys: key mapping's choices instead (#739).
    property bool keysMenu: false
    // What opened it, to put the keyboard back on when it closes.
    property Item opener: null
    // The opener's place in the window: the card sits beside it.
    property rect at: Qt.rect(0, 0, 0, 0)

    anchors.fill: parent
    visible: opened || menuFade.running
    z: 50

    // `keyboard`: opened from the keyboard, so the focused row shows it.
    // `keys`: key mapping's menu.
    function open(actions, from, keyboard, keys) {
        withActions = actions
        keysMenu = keys === true
        opener = from
        at = from ? from.mapToItem(toolbarMenu, 0, 0, from.width, from.height) : Qt.rect(0, 0, 0, 0)
        opened = true
        const reason = keyboard ? Qt.TabFocusReason : Qt.PopupFocusReason
        const first = menuCard.rows()[0]
        if (first)
            first.forceActiveFocus(reason)
        else
            menuCard.forceActiveFocus(reason)
    }
    function close(refocus) {
        if (!opened)
            return
        opened = false
        toolbarWakeTimer.restart()
        if (refocus === false)
            return
        if (opener && opener.visible && opener.activeFocusOnTab)
            opener.forceActiveFocus()
        else if (win.phase === "showing")
            video.forceActiveFocus()
    }
    // A row picked: the menu goes first, so what the row does (hiding
    // the toolbar, say) finds it closed.
    function pick(action) {
        close(true)
        action()
    }

    MouseArea {
        anchors.fill: parent
        enabled: toolbarMenu.opened
        acceptedButtons: Qt.AllButtons
        onPressed: toolbarMenu.close(true)
        onWheel: (wheel) => wheel.accepted = true
    }

    FocusScope {
        id: menuCard
        readonly property real room: toolbarMenu.height - 16
        readonly property rect at: toolbarMenu.at
        // Beside the opener, on the window's inner side, as far as the window allows.
        readonly property real wantX: win.sideToolbar
            ? (win.toolbarLeft ? at.x + at.width + 6 : at.x - width - 6)
            : (win.toolbarLeft ? at.x : at.x + at.width - width)
        readonly property real wantY: win.sideToolbar ? at.y
            : (win.toolbarBottom ? at.y - height - 6 : at.y + at.height + 6)
        x: Math.max(8, Math.min(toolbarMenu.width - width - 8, wantX))
        y: Math.max(8, Math.min(toolbarMenu.height - height - 8, wantY))
        width: Math.min(300, toolbarMenu.width - 16)
        height: Math.min(menuColumn.height + 12, room)
        opacity: toolbarMenu.opened ? 1 : 0
        scale: toolbarMenu.opened || Theme.reduceMotion ? 1 : 0.96
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { id: menuFade; duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        Accessible.role: Accessible.PopupMenu
        Accessible.name: toolbarMenu.keysMenu ? qsTranslate("MirrorWindow", "Key mapping")
            : toolbarMenu.withActions ? qsTranslate("MirrorWindow", "More") : qsTranslate("MirrorWindow", "Toolbar layout")

        // The rows the arrow keys move between, in order.
        function rows() {
            const out = []
            for (let i = 0; i < menuColumn.children.length; ++i) {
                const c = menuColumn.children[i]
                if (c.isMenuRow === true && c.visible)
                    out.push(c)
            }
            return out
        }
        function step(by) {
            const all = rows()
            if (all.length === 0)
                return
            const at = all.indexOf(win.activeFocusItem)
            const next = all[at < 0 ? (by > 0 ? 0 : all.length - 1) : (at + by + all.length) % all.length]
            next.forceActiveFocus(Qt.TabFocusReason)
            const top = next.mapToItem(menuScroll.contentItem, 0, 0).y
            if (top < menuScroll.contentY)
                menuScroll.contentY = top
            else if (top + next.height > menuScroll.contentY + menuScroll.height)
                menuScroll.contentY = top + next.height - menuScroll.height
        }
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Escape) {
                toolbarMenu.close(true)
            } else if (event.key === Qt.Key_Down) {
                step(1)
            } else if (event.key === Qt.Key_Up) {
                step(-1)
            } else if (event.key === Qt.Key_Home) {
                step(0 - rows().length)
            } else {
                return
            }
            event.accepted = true
        }
        onActiveFocusChanged: {
            // Tabbed out of it, or the window left: it closes.
            if (!activeFocus && toolbarMenu.opened)
                Qt.callLater(() => { if (!menuCard.activeFocus) toolbarMenu.close(false) })
        }

        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusLg
            color: Qt.rgba(0.1, 0.1, 0.1, 0.96)
            border.width: 1
            border.color: Qt.rgba(1, 1, 1, 0.12)
        }
        // Clicks on the card are its own.
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
        }

        Flickable {
            id: menuScroll
            anchors.fill: parent
            anchors.margins: 6
            contentHeight: menuColumn.height
            interactive: contentHeight > height
            clip: interactive
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: menuColumn
                width: menuScroll.width

                Repeater {
                    model: toolbarMenu.withActions
                        // Files is in the top bar's row, the sound in the compact one's.
                        ? [saveShotBtn, win.compactToolbar ? dragOutBtn : soundBtn, darkBtn, flexibleBtn, stayAwakeBtn,
                           screenOffBtn, rotateBtn, lockBtn, pinBtn, hideToolbarBtn]
                        : []
                    delegate: ToolbarMenuRow {
                        required property var modelData
                        visible: modelData.shown
                        iconPath: modelData.iconPath
                        text: modelData.label
                        checkable: modelData.on !== undefined
                        checked: modelData.on === true
                        onTriggered: toolbarMenu.pick(() => modelData.clicked())
                    }
                }
                Rectangle {
                    visible: toolbarMenu.withActions
                    anchors.left: parent.left
                    anchors.leftMargin: 4
                    width: parent.width - 8
                    height: visible ? 1 : 0
                    color: Qt.rgba(1, 1, 1, 0.12)
                }
                // Key mapping (#739): on or off, which profile, and what to do with it.
                ToolbarMenuRow {
                    visible: toolbarMenu.keysMenu
                    iconPath: Icons.gamepad
                    text: qsTranslate("MirrorWindow", "Use key mapping (%1)").arg(win.keymap.switchLabel || "`")
                    checkable: true
                    checked: win.mappingOn
                    onTriggered: toolbarMenu.pick(() => win.toggleMapping())
                }
                ToolbarMenuRow {
                    visible: toolbarMenu.keysMenu
                    text: qsTranslate("MirrorWindow", "Show keys on the picture")
                    checkable: true
                    checked: win.showKeys
                    onTriggered: toolbarMenu.pick(() => { win.showKeys = !win.showKeys })
                }
                Txt {
                    visible: toolbarMenu.keysMenu && (win.keymap.profiles || []).length > 0
                    anchors.left: parent.left
                    anchors.leftMargin: 10
                    width: parent.width - 20
                    // Padding, not a height made from implicitHeight: that
                    // height fed back into it (a binding loop).
                    topPadding: 10
                    role: "caption"
                    color: Qt.rgba(1, 1, 1, 0.6)
                    elide: Text.ElideRight
                    text: qsTranslate("MirrorWindow", "Profiles")
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                }
                Repeater {
                    model: toolbarMenu.keysMenu ? (win.keymap.profiles || []) : []
                    delegate: ToolbarMenuRow {
                        required property var modelData
                        text: modelData.name
                        exclusive: true
                        checked: win.keymap.file === modelData.file
                        onTriggered: toolbarMenu.pick(() => Keymap.select(win.mirrorKey, modelData.file))
                    }
                }
                Rectangle {
                    visible: toolbarMenu.keysMenu
                    anchors.left: parent.left
                    anchors.leftMargin: 4
                    width: parent.width - 8
                    height: visible ? 1 : 0
                    color: Qt.rgba(1, 1, 1, 0.12)
                }
                ToolbarMenuRow {
                    visible: toolbarMenu.keysMenu
                    iconPath: Icons.plus
                    text: qsTranslate("MirrorWindow", "New profile")
                    onTriggered: toolbarMenu.pick(() => win.newKeymap())
                }
                ToolbarMenuRow {
                    visible: toolbarMenu.keysMenu && win.hasKeymap
                    iconPath: Icons.edit
                    text: qsTranslate("MirrorWindow", "Edit")
                    onTriggered: toolbarMenu.pick(() => win.startEditingKeys())
                }
                ToolbarMenuRow {
                    visible: toolbarMenu.keysMenu
                    text: qsTranslate("MirrorWindow", "Import…")
                    onTriggered: toolbarMenu.pick(() => keymapImport.open())
                }
                ToolbarMenuRow {
                    visible: toolbarMenu.keysMenu && win.hasKeymap
                    iconPath: Icons.download
                    text: qsTranslate("MirrorWindow", "Export…")
                    onTriggered: toolbarMenu.pick(() => keymapExport.open())
                }
                ToolbarMenuRow {
                    visible: toolbarMenu.keysMenu && win.hasKeymap
                    iconPath: Icons.trash
                    text: qsTranslate("MirrorWindow", "Delete %1").arg(win.keymap.name || "")
                    onTriggered: toolbarMenu.pick(() => {
                        const name = win.keymap.name || ""
                        if (Keymap.remove(win.mirrorKey))
                            win.keymapNotice(qsTranslate("MirrorWindow", "Deleted %1.").arg(name))
                    })
                }
                Item {
                    visible: !toolbarMenu.keysMenu
                    width: parent.width
                    height: visible ? (toolbarMenu.withActions ? 14 : 4) : 0
                }
                Txt {
                    visible: !toolbarMenu.keysMenu
                    anchors.left: parent.left
                    anchors.leftMargin: 10
                    width: parent.width - 20
                    bottomPadding: 6
                    role: "caption"
                    color: Qt.rgba(1, 1, 1, 0.6)
                    elide: Text.ElideRight
                    text: qsTranslate("MirrorWindow", "Toolbar layout")
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                }
                Repeater {
                    model: toolbarMenu.keysMenu ? [] : [
                        { value: "top", label: qsTranslate("MirrorWindow", "Top bar") },
                        { value: "side", label: qsTranslate("MirrorWindow", "Side bar") },
                        { value: "compact", label: qsTranslate("MirrorWindow", "Compact") }
                    ]
                    delegate: ToolbarMenuRow {
                        required property var modelData
                        text: modelData.label
                        exclusive: true
                        checked: win.toolbarLayout === modelData.value
                        onTriggered: toolbarMenu.pick(() => { Preferences.mirrorToolbarLayout = modelData.value })
                    }
                }
                ToolbarMenuRow {
                    visible: !win.fullscreen && !toolbarMenu.keysMenu
                    text: qsTranslate("MirrorWindow", "Toolbar beside the picture")
                    checkable: true
                    checked: Preferences.mirrorToolbarOutside
                    onTriggered: toolbarMenu.pick(() => { Preferences.mirrorToolbarOutside = !Preferences.mirrorToolbarOutside })
                }
            }
        }
    }

    // A row of the toolbar's menu: an action, a choice of layout, or a switch.
    component ToolbarMenuRow: Item {
        id: row
        property string iconPath
        property string text
        property bool checkable: false
        property bool exclusive: false
        property bool checked: false
        readonly property bool isMenuRow: true
        signal triggered

        width: parent ? parent.width : 0
        height: 36
        activeFocusOnTab: true
        Accessible.role: exclusive ? Accessible.RadioButton : checkable ? Accessible.CheckBox : Accessible.MenuItem
        Accessible.name: text
        Accessible.checkable: checkable || exclusive
        Accessible.checked: checked
        Accessible.onPressAction: row.triggered()
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                row.triggered()
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusSm
            color: Qt.rgba(1, 1, 1, rowTap.pressed ? 0.14 : rowHover.hovered ? 0.08 : 0)
            border.width: Theme.focusVisible(row) ? 2 : 0
            border.color: Theme.primary
        }
        Icon {
            id: rowIcon
            anchors.left: parent.left
            anchors.leftMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            size: 18
            visible: row.iconPath.length > 0
            name: row.iconPath
            color: row.checked ? Theme.primary : Qt.rgba(1, 1, 1, 0.87)
        }
        Txt {
            anchors.left: parent.left
            anchors.leftMargin: row.iconPath.length > 0 ? 36 : 10
            anchors.right: rowCheck.left
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            elide: Text.ElideRight
            role: "body"
            color: "white"
            text: row.text
        }
        Icon {
            id: rowCheck
            anchors.right: parent.right
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            size: 18
            name: Icons.check
            color: Theme.primary
            opacity: row.checked ? 1 : 0
        }
        HoverHandler { id: rowHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { id: rowTap; onTapped: row.triggered() }
    }
}
