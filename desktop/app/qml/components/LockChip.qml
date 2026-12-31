// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Shown on a locked feature: what unlocks it and how long it takes, e.g.
// "Elevated · ~2 min". `feature` is AppController.featureState(...).
Rectangle {
    id: chip
    property var feature: ({})
    property real maxWidth: parent ? parent.width : 0
    // Whose feature it is, when it's set up on this PC (an iPhone's Bluetooth).
    property string deviceId

    readonly property string label: {
        const s = feature || {}
        switch (s.action) {
        case "raisePower": return s.target === "elevated" ? qsTr("Elevated") : qsTr("Assist")
        case "grantPermission":
            return s.target === "notification_access" ? qsTr("Notification access")
                 : s.target === "dnd_access" ? qsTr("Do Not Disturb access")
                 : s.target === "write_settings" ? qsTr("System settings")
                                                       : qsTr("Permission needed")
        case "enableAddon": return s.target === "pc_screen" ? qsTr("Not set up there") : qsTr("Add-on")
        case "enablePath": return qsTr("Connect over mobile data")
        case "enableToggle": return qsTr("Off")
        case "allowOnPhone": return qsTr("Allow on phone")
        case "updateApp": return qsTr("Update app")
        case "setUpBluetooth": return qsTr("Set up Bluetooth")
        default: return s.state === "unsupported" ? unsupportedLabel(s.reason || "") : ""
        }
    }
    // The core's UnsupportedReason, e.g. "windows:22000", "android:11", "harmonyos", "headless" or "iphone".
    function unsupportedLabel(reason) {
        if (Iphone.out(feature))
            return Iphone.label(feature)
        const [kind, needs] = reason.split(":")
        if (kind === "windows")
            return needs === "22000" ? qsTr("Needs Windows 11") : qsTr("Needs a newer Windows")
        if (kind === "android" && needs)
            return qsTr("Needs Android %1").arg(Format.digits(needs))
        if (kind === "harmonyos")
            return qsTr("Not on HarmonyOS")
        if (kind === "headless")
            return qsTr("Not on a server")
        return qsTr("Unavailable")
    }

    readonly property string lockKind: {
        const s = feature || {}
        if (s.action === "raisePower")
            return s.target === "elevated" ? "elevated" : "assist"
        if (s.action === "grantPermission")
            return "permission"
        // Something missing on the other PC: nothing in this one's Settings adds it.
        if (s.action === "enableAddon" && s.target === "pc_screen")
            return "otherPc"
        return s.action || ""
    }

    property string helpText: {
        const s = feature || {}
        switch (lockKind) {
        case "assist":
            return qsTr("On your phone, open NectarLink › Settings › Power and permissions and tap Allow under Assist.")
        case "elevated":
            return qsTr("On the phone, set up Elevated in NectarLink › Settings › Power and permissions. Or plug it into this PC with USB debugging on. That needs adb: Settings › Install on a phone.")
        case "permission":
            if (s.target === "notification_access")
                return qsTr("On your phone, open NectarLink and allow Notification access.")
            if (s.target === "dnd_access")
                return qsTr("On your phone, open NectarLink and allow Do Not Disturb access.")
            if (s.target === "write_settings")
                return qsTr("On your phone, open NectarLink and allow Modify system settings.")
            return qsTr("Open NectarLink on your phone and allow this in Settings.")
        case "otherPc":
            return qsTr("That PC lacks something it needs to show its screen. Open Settings › Connection Doctor there to see what, then restart NectarLink on it.")
        case "enableAddon":
            return qsTr("Set up the virtual camera in Settings › Camera.")
        case "enablePath":
            return qsTr("Open Settings › Connection and turn on Connect over mobile data.")
        case "enableToggle":
            return qsTr("It's off for this device. Turn it on in Settings.")
        case "allowOnPhone":
            return qsTr("Ask the phone to allow it in Settings › Permissions.")
        case "setUpBluetooth":
            return qsTr("An iPhone gives this to a PC over Bluetooth, with no app open. It takes about five minutes to set up.")
        default:
            return Iphone.out(s) ? Iphone.words(s) : label
        }
    }

    // The section of Settings (#293) where a device's switch for this PC lives.
    function sectionForToggle(toggle) {
        switch (toggle) {
        case "notifications": return "notifications"
        case "messages": return "messages"
        case "calls": case "call_audio": case "contacts": return "calls"
        case "clipboard": case "clipboard_receive": return "clipboard"
        case "photos": return "photos"
        case "mirroring": case "pc_mirror": return "screen"
        case "webcam": case "pc_camera": return "camera"
        case "media": case "mic": return "sound"
        case "toggles": case "remote_input": case "commands": return "control"
        case "pc_actions": case "unlock": return "lock_wake"
        }
        return "files"
    }

    visible: label.length > 0
    implicitHeight: 22
    implicitWidth: textItem.implicitWidth + 34
    width: maxWidth > 0 ? Math.min(implicitWidth, maxWidth) : implicitWidth
    radius: Theme.pill(height)
    color: "transparent"
    border.width: 1
    border.color: Theme.outlineVariant
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: chip.label
    Accessible.description: chip.helpText
    Accessible.onPressAction: chip.activate()
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            event.accepted = true
            if (!event.isAutoRepeat)
                chip.activate()
        } else if (event.key === Qt.Key_Escape && chip.helpShown) {
            event.accepted = true
            chip.hideHelp()
        }
    }
    onActiveFocusChanged: if (!activeFocus) hideHelp()

    // To the page of Settings that unlocks it, or, when that's done on the
    // phone, how.
    function activate() {
        const s = feature || {}
        if (lockKind === "setUpBluetooth") {
            hideHelp()
            Iphone.openBluetooth(deviceId)
            return
        }
        const page = lockKind === "enableAddon" ? "camera"
            : lockKind === "enableToggle" ? sectionForToggle(s.target || "")
            : lockKind === "allowOnPhone" ? "permissions"
            : lockKind === "enablePath" ? "connection" : ""
        if (page.length > 0) {
            hideHelp()
            AppController.triggerHighlight("settings:" + page)
        } else if (helpShown && pinned) {
            hideHelp()
        } else {
            showHelp()
            pinned = true
        }
    }

    // The help shows while the pointer is here, or until the next click or
    // Escape once it was asked for.
    property bool helpShown: false
    property bool pinned: false
    function showHelp() {
        if (helpText.length === 0)
            return
        helpLoader.active = true
        helpLoader.item.reposition()
        helpShown = true
    }
    function hideHelp() {
        helpShown = false
        pinned = false
    }

    Row {
        id: row
        anchors.centerIn: parent
        spacing: 5
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            size: 16
            name: Icons.lock
            color: Theme.surfaceContentVariant
        }
        Txt {
            id: textItem
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, Math.max(0, chip.width - 34))
            text: chip.label
            role: "caption"
            muted: true
            elide: Text.ElideRight
            fontSizeMode: Text.HorizontalFit
            minimumPixelSize: 10
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: -3
        radius: chip.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(chip)
    }

    Timer {
        interval: 220
        running: lockMouse.containsMouse && chip.visible && chip.enabled && !chip.helpShown
        onTriggered: chip.showHelp()
    }
    onVisibleChanged: if (!visible) hideHelp()
    onEnabledChanged: if (!enabled) hideHelp()

    // Built the first time it's wanted: most chips are never asked.
    Loader {
        id: helpLoader
        active: false
        sourceComponent: Rectangle {
            id: helpTooltip
            // Always in the window's top layer: its position is worked out there
            // before it shows (attached to the chip until visible, it came out
            // at the window's top-left corner).
            parent: chip.Window.contentItem ? chip.Window.contentItem : chip
            onParentChanged: if (chip.helpShown) reposition()
            z: 1000
            visible: opacity > 0 && chip.helpText.length > 0
            opacity: chip.helpShown && chip.visible && chip.enabled ? 1 : 0
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
            width: Math.min(helpTipTxt.implicitWidth + 20, 320)
            height: helpTipTxt.implicitHeight + 12
            radius: Theme.graphite ? Theme.radiusXs : Theme.radiusSm
            color: Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest
            border.width: 1
            border.color: Theme.outlineVariant
            onWidthChanged: if (chip.helpShown) reposition()
            onHeightChanged: if (chip.helpShown) reposition()

            function reposition() {
                const host = parent
                if (!host || host.width <= 0 || host.height <= 0)
                    return
                const w = width
                const h = height
                const below = chip.mapToItem(host, chip.width / 2, chip.height + 6)
                const above = chip.mapToItem(host, chip.width / 2, -h - 6)
                const maxX = Math.max(8, host.width - w - 8)
                x = Math.round(Math.max(8, Math.min(maxX, below.x - w / 2)))
                y = Math.round((below.y + h + 8 <= host.height) ? below.y : Math.max(8, above.y))
            }

            Txt {
                id: helpTipTxt
                anchors.centerIn: parent
                width: Math.min(implicitWidth, 300)
                wrapMode: Text.WordWrap
                role: "caption"
                color: Theme.surfaceContent
                text: chip.helpText
            }

            TapHandler { onTapped: chip.hideHelp() }
        }
    }

    MouseArea {
        id: lockMouse
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Theme.controlCursor
        onContainsMouseChanged: if (!containsMouse && !chip.pinned) chip.hideHelp()
        onClicked: chip.activate()
    }
}
