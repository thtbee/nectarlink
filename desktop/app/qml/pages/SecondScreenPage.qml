// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Second screen: show this PC's screen on a paired phone as an extended virtual monitor.
Item {
    id: page
    property bool active: false
    visible: active
    // The phone picked in the sidebar; SecondScreen resolves the default when
    // this is empty (the first paired phone).
    property string deviceId
    property string deviceName

    onDeviceIdChanged: {
        if ((page.deviceId || "").length > 0 && SecondScreen.deviceId !== page.deviceId)
            SecondScreen.setSelectedDevice(page.deviceId)
    }

    signal pairRequested()
    signal settingsRequested(string target)

    readonly property bool phoneControlled: SecondScreen.active === true && SecondScreen.origin === "phone"

    function blockerText(code) {
        switch (code) {
        case "no_device":
        case "no_device_selected":
            return qsTr("Pair a phone to use Second screen.")
        case "offline":
            return qsTr("The selected phone is not connected.")
        case "missing_capability":
            return qsTr("This phone needs a newer NectarLink version for Second screen.")
        case "capture_unavailable":
            return qsTr("Screen capture is not available on this PC.")
        case "pc_mirror_off":
            return qsTr("Turn on “Use this PC’s screen on this phone” for this device.")
        case "session_active":
            return qsTr("A Second screen session is already active.")
        default:
            return ""
        }
    }

    function statusText(code) {
        switch (code) {
        case "starting": return qsTr("Starting…")
        case "active": return qsTr("Connected.")
        case "stopped": return qsTr("Stopped.")
        case "busy": return qsTr("A Second screen session is already active.")
        case "timeout": return qsTr("The phone did not respond in time.")
        case "denied": return qsTr("The request was denied.")
        case "unsupported": return qsTr("This phone does not support this action.")
        case "not_found": return qsTr("The selected phone was not found.")
        case "not_running": return qsTr("NectarLink is not running.")
        case "start_failed": return qsTr("Could not start Second screen.")
        case "no_virtual_display": return qsTr("No virtual/secondary display found. Install a virtual display driver (for example VDD) to use Extend.")
        case "driver_missing": return qsTr("The Virtual Display Driver is not installed. Install it to use Extend.")
        case "virtual_display_failed": return qsTr("Could not create the virtual monitor. Check the Virtual Display Driver installation.")
        case "monitor_not_found": return qsTr("The virtual monitor did not appear. Enable it in Windows Settings › System › Display, then try again.")
        case "pipe_not_ready":
        case "pipe_busy": return qsTr("The Virtual Display Driver is starting up. Try again in a moment.")
        case "pipe_missing": return qsTr("The Virtual Display Driver is not responding. Reinstall it from its official release page.")
        case "settings_unwritable": return qsTr("Could not write the Virtual Display Driver settings.")
        case "open_failed": return qsTr("Could not open the driver’s download page.")
        case "not_implemented": return qsTr("PC-initiated start is not available yet.")
        case "import_failed": return qsTr("Could not read the backup file.")
        case "export_failed": return qsTr("Could not save the backup file.")
        case "invalid_backup":
        case "wrong_format":
        case "invalid_schema":
            return qsTr("This file is not a valid Second screen backup.")
        case "newer_schema": return qsTr("This backup was made by a newer version of NectarLink.")
        case "too_large": return qsTr("This backup file is too large.")
        case "invalid_path": return qsTr("Choose a valid file.")
        case "save_failed": return qsTr("Could not save settings.")
        default: return ""
        }
    }

    function originText(code) {
        switch (code) {
        case "pc": return qsTr("Started from this PC")
        case "phone": return qsTr("Started from the phone")
        default: return ""
        }
    }

    ScrollRail { flick: flick }
    Flickable {
        id: flick
        anchors.fill: parent
        contentHeight: column.height + Theme.contentPadding * 2
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: column
            readonly property real maxContentWidth: 1680
            width: Math.min(parent.width - Theme.contentPadding * 2, maxContentWidth)
            x: Math.round((parent.width - width) / 2)
            y: Theme.contentPadding
            spacing: Theme.gutter

            Txt {
                width: parent.width
                role: "page"
                text: qsTr("Second screen")
            }

            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Show this PC’s screen on a paired phone.")
            }

            Card {
                id: emptyCard
                width: column.width
                visible: !SecondScreen.available && (SecondScreen.blocker === "no_device" || SecondScreen.blocker === "no_device_selected")
                padding: 16

                Column {
                    width: parent.width
                    spacing: Theme.gutter

                    Txt { width: parent.width; role: "title"; text: qsTr("No phone paired"); wrapMode: Text.WordWrap }
                    Txt { width: parent.width; role: "body"; muted: true; wrapMode: Text.WordWrap; text: qsTr("Pair a phone to use it as a second screen for this PC.") }
                    Row {
                        spacing: Theme.space(2)
                        Button { text: qsTr("Pair a phone"); onClicked: page.pairRequested() }
                    }
                }
            }

            // Connection (D3)
            Card {
                width: column.width
                visible: !emptyCard.visible
                padding: 16

                Column {
                    width: parent.width
                    spacing: Theme.gutter

                    Txt { width: parent.width; role: "title"; text: qsTr("Connection") }
                    Txt { width: parent.width; visible: (page.deviceName || "").length > 0; role: "body"; wrapMode: Text.WordWrap; text: page.deviceName }

                    Txt {
                        width: parent.width
                        role: "body"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: {
                            if (SecondScreen.active) return qsTr("Active")
                            if (SecondScreen.starting) return qsTr("Starting…")
                            const b = page.blockerText(SecondScreen.blocker)
                            if (b.length > 0) return b
                            return qsTr("Ready to start.")
                        }
                    }

                    Txt { width: parent.width; visible: page.originText(SecondScreen.origin).length > 0; role: "body"; muted: true; wrapMode: Text.WordWrap; text: page.originText(SecondScreen.origin) }
                    Txt { width: parent.width; visible: page.phoneControlled; role: "body"; muted: true; wrapMode: Text.WordWrap; text: qsTr("Controlled by phone") }
                    Txt {
                        width: parent.width
                        visible: (SecondScreen.statusCode || "").length > 0 && SecondScreen.statusCode !== "active" && SecondScreen.statusCode !== "starting"
                        role: "body"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: page.statusText(SecondScreen.statusCode) || page.blockerText(SecondScreen.statusCode)
                    }

                    Row {
                        spacing: Theme.space(2)
                        Button {
                            text: qsTr("Start")
                            busy: SecondScreen.starting
                            enabled: SecondScreen.available && !SecondScreen.starting && !SecondScreen.active && !page.phoneControlled
                            onClicked: SecondScreen.start(page.deviceId || SecondScreen.deviceId)
                        }
                        Button {
                            text: qsTr("Stop")
                            enabled: SecondScreen.active || SecondScreen.starting
                            onClicked: SecondScreen.stop(page.deviceId || SecondScreen.deviceId)
                        }
                    }
                }
            }

            // Display, Video, Input and Backup, shared with Settings (E2).
            SecondScreenOptions {
                width: column.width
                visible: !emptyCard.visible
                onSettingsRequested: (target) => page.settingsRequested(target)
            }
        }
    }

}
