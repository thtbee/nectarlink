// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Connection: doctor, network, API and logs.
SettingsSection {
    required property Item page
    required property OnDemand networkInterfaceSheet
    required property Loader relaySheet
    required property OnDemand logSheet

    settingsSection: "connection"
    iconPath: page.category("connection").icon
    title: page.sectionTitle("connection")
    subtitle: page.category("connection").subtitle
    groupLabel: page.groupLabelFor("connection")
    onePage: page.onePage
    shown: page.sectionShown("connection")
    isNew: page.newSections.indexOf("connection") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("connection")

    Card {
        width: parent.width
        Column {
            width: parent.width
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.wifi
                title: qsTranslate("SettingsPage", "Connection Doctor")
                description: qsTranslate("SettingsPage", "Diagnose and fix firewall, network, or VPN issues.")
                Button {
                    variant: "tonal"
                    size: "sm"
                    text: qsTranslate("SettingsPage", "Check")
                    onClicked: Diagnostics.runDoctor()
                }
            }
            Divider { width: parent.width }
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.signal
                title: qsTranslate("SettingsPage", "Connect over mobile data")
                description: qsTranslate("SettingsPage", "Stay connected over LTE/5G or relay when away from Wi-Fi.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Connect over mobile data")
                    checked: Preferences.awayMode
                    onToggled: function(v) { Preferences.awayMode = v }
                }
            }
            Divider { width: parent.width }
            // #439: off, NectarLink never asks a phone on a cable for USB debugging.
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.usb
                title: qsTranslate("SettingsPage", "Use USB debugging")
                newKey: "usb-debugging"
                description: Preferences.usbDebugging !== Preferences.usbDebuggingAtStart()
                    ? qsTranslate("SettingsPage", "Applies when NectarLink restarts.")
                    : Preferences.usbDebugging
                        ? qsTranslate("SettingsPage", "Connect, pair, install the app and start Elevated over a USB cable. Your phone asks once to allow USB debugging. Elevated also starts without a cable over Wireless debugging on the phone.")
                        : qsTranslate("SettingsPage", "Off: NectarLink never asks a phone on a cable for USB debugging. Wi-Fi works as usual, and Elevated can still start over Wireless debugging on the phone.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Use USB debugging")
                    checked: Preferences.usbDebugging
                    onToggled: function(v) { Preferences.usbDebugging = v }
                }
            }
            Divider { width: parent.width }
            // #1733: a page for one adb command at a time on the selected phone.
            ListRow {
                objectName: "adbCommandsRow"
                width: parent.width
                iconPath: StrokeIcons.terminal
                title: qsTranslate("SettingsPage", "adb commands")
                newKey: "adb-commands"
                description: qsTranslate("SettingsPage", "Adds a page to the sidebar that runs adb commands on the selected phone, over a cable or Wireless debugging. They run only from this PC.")
                reason: AdbCommands.enabled && !Preferences.usbDebugging
                    ? qsTranslate("SettingsPage", "Needs Use USB debugging, which is off.") : ""
                Row {
                    spacing: 8
                    Button {
                        objectName: "adbCommandsOpen"
                        anchors.verticalCenter: parent.verticalCenter
                        visible: AdbCommands.enabled
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: AppController.currentPage = "adb"
                    }
                    Toggle {
                        objectName: "adbCommandsToggle"
                        anchors.verticalCenter: parent.verticalCenter
                        label: qsTranslate("SettingsPage", "adb commands")
                        checked: AdbCommands.enabled
                        onToggled: function(v) { AdbCommands.turn(v) }
                    }
                }
            }
            Divider { width: parent.width; visible: Qt.platform.os !== "osx" }
            // #313: a phone paired over Bluetooth stays reachable without Wi-Fi or data.
            // One switch: turning it on turns Bluetooth on too, and the line under it
            // says where the link stands, with the button that fixes what's missing.
            ListRow {
                id: bluetoothLinkRow
                objectName: "bluetoothLinkRow"
                readonly property string status: Preferences.bluetoothLink ? Diagnostics.bluetoothLinkStatus : "off"
                readonly property bool canFix: status === "bt_off" || status === "not_paired"
                width: parent.width
                readonly property bool platformExcluded: page.onMac
                visible: !platformExcluded
                iconPath: StrokeIcons.bluetooth
                title: qsTranslate("SettingsPage", "Bluetooth when there's no network")
                newKey: "bluetooth-link"
                description: qsTranslate("SettingsPage", "A phone paired with this PC in Bluetooth settings stays connected without Wi-Fi or data, for notifications, texts, calls and the clipboard. Turn it on in the phone's Settings too.")
                reason: status === "no_adapter" ? qsTranslate("SettingsPage", "This PC has no Bluetooth")
                    : status === "bt_off" ? qsTranslate("SettingsPage", "Bluetooth is off on this PC")
                    : status === "not_paired" ? qsTranslate("SettingsPage", "No phone is paired over Bluetooth yet. Open Bluetooth settings on the phone, then select Pair over Bluetooth.")
                    : status === "ready" ? qsTranslate("SettingsPage", "Ready for when there's no network")
                    : status === "waiting" ? qsTranslate("SettingsPage", "Waiting for the phone")
                    : status === "connected" ? qsTranslate("SettingsPage", "Connected over Bluetooth")
                    : ""
                reasonMuted: status === "ready" || status === "waiting" || status === "connected"
                Row {
                    spacing: 8
                    Button {
                        objectName: "bluetoothLinkFix"
                        anchors.verticalCenter: parent.verticalCenter
                        visible: bluetoothLinkRow.canFix
                        variant: "tonal"
                        size: "sm"
                        text: bluetoothLinkRow.status === "bt_off" ? qsTranslate("SettingsPage", "Turn on Bluetooth") : qsTranslate("SettingsPage", "Pair over Bluetooth")
                        onClicked: {
                            if (bluetoothLinkRow.status === "bt_off")
                                Diagnostics.turnOnBluetoothLink()
                            else
                                Diagnostics.pairOverBluetooth()
                        }
                    }
                    Toggle {
                        objectName: "bluetoothLinkToggle"
                        anchors.verticalCenter: parent.verticalCenter
                        label: qsTranslate("SettingsPage", "Bluetooth when there's no network")
                        checked: Preferences.bluetoothLink
                        onToggled: function(v) {
                            Preferences.bluetoothLink = v
                            if (v)
                                Diagnostics.turnOnBluetoothLink()
                        }
                    }
                    // Back from Bluetooth settings: the phone may be paired now.
                    Connections {
                        target: Qt.application
                        enabled: Preferences.bluetoothLink && bluetoothLinkRow.visible
                        function onStateChanged() {
                            if (Qt.application.state === Qt.ApplicationActive)
                                Diagnostics.recheckBluetoothLink()
                        }
                    }
                }
            }
            Divider { width: parent.width; visible: Qt.platform.os === "linux" }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: Qt.platform.os !== "linux"
                visible: !platformExcluded
                iconPath: StrokeIcons.wifi
                title: qsTranslate("SettingsPage", "Network interface")
                description: qsTranslate("SettingsPage", "Local connections switch after a restart. Relays switch right away if the app started with an interface selected.")
                Button {
                    variant: "tonal"
                    size: "sm"
                    text: Preferences.networkInterface || qsTranslate("SettingsPage", "System default")
                    onClicked: {
                        const sheet = networkInterfaceSheet.load()
                        sheet.options = JSON.parse(Diagnostics.networkInterfaces())
                        sheet.failed = false
                        sheet.open()
                    }
                }
            }
            Divider { width: parent.width }
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.globe
                title: qsTranslate("SettingsPage", "Relay servers")
                description: qsTranslate("SettingsPage", "View active routes, check latency and manage relay servers.")
                Button {
                    variant: "tonal"
                    size: "sm"
                    text: qsTranslate("SettingsPage", "Manage")
                    onClicked: relaySheet.open()
                }
            }
            Divider { width: parent.width }
            ListRow {
                objectName: "localApiRow"
                width: parent.width
                iconPath: StrokeIcons.terminal
                title: qsTranslate("SettingsPage", "Local automation API")
                description: (Preferences.localApiEnabled && Preferences.localApiState === "listening"
                    ? qsTranslate("SettingsPage", "Listening on 127.0.0.1:%1 · Token in %2").arg(Preferences.localApiPort).arg(Preferences.localApiTokenPath)
                    : qsTranslate("SettingsPage", "Local HTTP server (127.0.0.1:%1) for scripts and tools.").arg(Preferences.localApiPort))
                    + "\n" + qsTranslate("SettingsPage", "Tools that use it can send texts, place calls, send files and press Deck tiles without asking you.")
                reason: {
                    if (!Preferences.localApiEnabled)
                        return ""
                    if (Preferences.localApiState === "taken")
                        return qsTranslate("SettingsPage", "It isn't running: something else on this PC uses port %1. Choose another one.").arg(Preferences.localApiPort)
                    if (Preferences.localApiState === "failed")
                        return qsTranslate("SettingsPage", "It couldn't start. Turn it off and on to try again.")
                    return ""
                }
                Row {
                    spacing: 10
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 76
                        height: 32
                        radius: Theme.radiusSm
                        color: Theme.surfaceContainerHighest
                        border.width: localApiPortEdit.activeFocus ? 2 : 1
                        border.color: localApiPortEdit.activeFocus ? Theme.primary : Theme.outlineVariant
                        Field {
                            id: localApiPortEdit
                            objectName: "localApiPortEdit"
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            verticalAlignment: TextInput.AlignVCenter
                            horizontalAlignment: TextInput.AlignHCenter
                            font.family: Theme.fontMono
                            font.pixelSize: Theme.textPx(12)
                            Accessible.name: qsTranslate("SettingsPage", "Local automation API port")
                            text: String(Preferences.localApiPort)
                            validator: IntValidator { bottom: 1024; top: 65535 }
                            onEditingFinished: {
                                const parsed = parseInt(text, 10)
                                if (!isNaN(parsed) && parsed >= 1024 && parsed <= 65535)
                                    Preferences.localApiPort = parsed
                                else
                                    text = String(Preferences.localApiPort)
                            }
                        }
                    }
                    Toggle {
                        anchors.verticalCenter: parent.verticalCenter
                        label: qsTranslate("SettingsPage", "Local automation API")
                        checked: Preferences.localApiEnabled
                        onToggled: (on) => Preferences.localApiEnabled = on
                    }
                }
            }
            Divider { width: parent.width; visible: Preferences.localApiEnabled }
            ListRow {
                width: parent.width
                visible: Preferences.localApiEnabled
                iconPath: StrokeIcons.bell
                title: qsTranslate("SettingsPage", "Notifications and messages")
                newKey: "api-notifications"
                description: qsTranslate("SettingsPage", "Tools using the API can also read your phones' notifications, conversations, call history and photos. Apps you hide stay hidden.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Notifications and messages")
                    checked: Preferences.localApiPrivate
                    onToggled: (on) => Preferences.localApiPrivate = on
                }
            }
            Divider { width: parent.width }
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.terminal
                title: qsTranslate("SettingsPage", "Detailed log")
                description: qsTranslate("SettingsPage", "Logs more about the USB cable, the connection and calls' sound, to find what went wrong. Names, numbers and messages are never logged.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Detailed log")
                    checked: Preferences.detailedLog
                    onToggled: (on) => Preferences.detailedLog = on
                }
            }
            Divider { width: parent.width }
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.code
                title: qsTranslate("SettingsPage", "View the log")
                description: qsTranslate("SettingsPage", "The end of this app's log, as it goes. Pick a word to show only the lines with it, such as usb.")
                Button {
                    variant: "outline"
                    size: "sm"
                    text: qsTranslate("SettingsPage", "View")
                    onClicked: logSheet.load().show()
                }
            }
        }
    }
}
