// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Devices: the paired devices, this PC's name and hotspots.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand unpairSheet
    required property OnDemand hotspotSheet

    settingsSection: "devices"
    iconPath: page.category("devices").icon
    title: page.sectionTitle("devices")
    subtitle: page.category("devices").subtitle
    groupLabel: page.groupLabelFor("devices")
    onePage: page.onePage
    shown: page.sectionShown("devices")
    isNew: page.newSections.indexOf("devices") >= 0
    badgeText: DeviceList.count > 0 ? Format.digits(DeviceList.count) : ""
    prefetch: page.buildRest
    onToggled: page.toggleSection("devices")

    SettingsBody {
        // No devices yet.
        Card {
            width: parent.width
            visible: DeviceList.count === 0
            Column {
                width: parent.width
                spacing: 10
                Txt {
                    width: parent.width
                    text: qsTranslate("SettingsPage", "No devices paired yet")
                    role: "title"
                }
                Txt {
                    width: parent.width
                    text: qsTranslate("SettingsPage", "Pair your phone to get started.")
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                }
                Row {
                    spacing: 8
                    Button {
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.plus
                        text: qsTranslate("SettingsPage", "Pair a device")
                        onClicked: page.pairRequested()
                    }
                    Button {
                        variant: "text"
                        size: "sm"
                        iconPath: Icons.usb
                        text: qsTranslate("SettingsPage", "Install on a phone")
                        onClicked: page.showSection("install_phone")
                    }
                }
            }
        }

        // Every paired device, stacked. By ID: a phone coming near or
        // going would otherwise make its card, and its switch, again.
        Repeater {
            model: SyncModel { rows: settingsLogic.deviceIds.split(",") }
            delegate: Card {
                id: deviceCard
                // The device's ID.
                required property string rid
                readonly property var device: settingsLogic.device(rid) || ({})
                readonly property string deviceId: rid
                readonly property string name: device.name || ""
                readonly property bool online: Boolean(device.online)
                readonly property bool isPc: device.role === "pc"
                readonly property string proximity: device.proximity || ""
                readonly property bool awayControl: Boolean(device.awayControl)
                width: parent.width

                Accessible.role: Accessible.Grouping
                Accessible.name: name

                Column {
                    width: parent.width
                    spacing: 14
                    Glides {}
                    Row {
                        width: parent.width
                        spacing: 12
                        Avatar {
                            strokeIconPath: deviceCard.device.role === "tablet" ? StrokeIcons.settingsTablet
                                : deviceCard.isPc ? StrokeIcons.settingsPc : StrokeIcons.settingsPhone
                            emphasized: deviceCard.online
                        }
                        Column {
                            objectName: "deviceWords:" + deviceCard.deviceId
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - 36 - 12 - unpair.width - 12
                            Txt { width: parent.width; text: deviceCard.name; role: "title"; elide: Text.ElideRight }
                            Row {
                                width: parent.width
                                spacing: 6
                                StatusDot {
                                    id: stateDot
                                    // Beside the first line when the words need two.
                                    y: (stateWords.height / stateWords.lineCount - height) / 2
                                    online: deviceCard.online
                                }
                                Txt {
                                    id: stateWords
                                    width: parent.width - stateDot.width - parent.spacing
                                    wrapMode: Text.WordWrap
                                    text: deviceCard.online ? qsTranslate("SettingsPage", "Connected")
                                        : deviceCard.device.asleep ? Iphone.asleepWord + " · " + Iphone.asleepNote(deviceCard.device.role, deviceCard.deviceId)
                                        : qsTranslate("SettingsPage", "Not connected")
                                    role: "bodySmall"
                                    muted: true
                                }
                            }
                        }
                        Button {
                            id: unpair
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "outline"
                            size: "sm"
                            iconPath: Icons.unlink
                            text: qsTranslate("SettingsPage", "Unpair")
                            Accessible.name: qsTranslate("SettingsPage", "Unpair %1").arg(deviceCard.name)
                            onClicked: {
                                    const sheet = unpairSheet.load()
                                    sheet.deviceId = deviceCard.deviceId
                                    sheet.deviceName = deviceCard.name
                                    sheet.open()
                            }
                        }
                    }
                    // Kept in the sidebar, a click away (#873).
                    ListRow {
                        id: railRow
                        width: parent.width
                        // Paired ones only: those are what count toward the limit.
                        readonly property var pinned: {
                            let ids = []
                            try { ids = JSON.parse(Preferences.railDevices || "[]") } catch (e) { ids = [] }
                            return Array.isArray(ids) && DeviceList.revision >= 0
                                ? ids.filter(id => DeviceList.rowOf(id) >= 0) : []
                        }
                        readonly property bool isPinned: pinned.indexOf(deviceCard.deviceId) >= 0
                        readonly property bool full: !isPinned && pinned.length >= Preferences.maxRailDevices()
                        iconPath: Icons.pin
                        newKey: "pin-to-sidebar"
                        title: qsTranslate("SettingsPage", "Pin to the sidebar")
                        description: railRow.full
                            ? qsTranslate("SettingsPage", "Up to %n devices can be pinned.", "", Preferences.maxRailDevices())
                            : qsTranslate("SettingsPage", "Switch to it in one click.")
                        Toggle {
                            label: qsTranslate("SettingsPage", "Pin %1 to the sidebar", "%1 is a device name").arg(deviceCard.name)
                            checked: railRow.isPinned
                            enabled: !railRow.full
                            onToggled: (on) => Preferences.setRailPinned(deviceCard.deviceId, on)
                        }
                    }
                    // #1905: nothing but Bluetooth for this phone. It's one setting for the two, which
                    // the phone takes over once it's connected that way.
                    ListRow {
                        id: bluetoothOnlyRow
                        objectName: "bluetoothOnly:" + deviceCard.deviceId
                        readonly property bool platformExcluded: page.onMac
                        readonly property var only: settingsLogic.bluetoothOnly(deviceCard.deviceId)
                        readonly property bool isOn: Boolean(only.on)
                        // The link's own setting is off, unless it runs for this alone.
                        readonly property string link: Preferences.bluetoothLink || isOn ? Diagnostics.bluetoothLinkStatus : "off"
                        width: parent.width
                        visible: !platformExcluded && !deviceCard.isPc && deviceCard.device.os !== Iphone.os
                        iconPath: StrokeIcons.bluetooth
                        newKey: "bluetooth-only"
                        title: qsTranslate("SettingsPage", "Bluetooth only")
                        description: qsTranslate("SettingsPage", "Never uses Wi-Fi, the internet or a cable with this phone. Files, photos and mirroring need one of those.")
                        reason: link === "no_adapter" ? qsTranslate("SettingsPage", "This PC has no Bluetooth")
                            : link === "bt_off" ? qsTranslate("SettingsPage", "Bluetooth is off on this PC")
                            : link === "not_paired" ? qsTranslate("SettingsPage", "No phone is paired over Bluetooth yet. Open Bluetooth settings on the phone, then select Pair over Bluetooth.")
                            : isOn || link === "" ? (deviceCard.online || link === "" ? "" : qsTranslate("SettingsPage", "Waiting for the phone"))
                            : only.there ? qsTranslate("SettingsPage", "It's on for this PC on %1. Turn it off there, or bring it near to connect over Bluetooth.").arg(deviceCard.name)
                            : link === "off" ? qsTranslate("SettingsPage", "Turn on \"Bluetooth when there's no network\" first, under Connection.")
                            : !only.possible ? qsTranslate("SettingsPage", "Turn on \"Bluetooth when there's no network\" on %1 first. It needs NectarLink 0.1.9.").arg(deviceCard.name)
                            : ""
                        reasonMuted: isOn && link !== "no_adapter" && link !== "bt_off" && link !== "not_paired"
                        Toggle {
                            objectName: "bluetoothOnlyToggle"
                            label: qsTranslate("SettingsPage", "Bluetooth only with %1", "%1 is a device name").arg(deviceCard.name)
                            checked: bluetoothOnlyRow.isOn
                            // It can always be turned off.
                            enabled: bluetoothOnlyRow.isOn || Boolean(bluetoothOnlyRow.only.possible)
                            onToggled: (on) => Diagnostics.setBluetoothOnly(deviceCard.deviceId, on)
                        }
                    }
                    // Set on the phone (#862): read-only here.
                    ListRow {
                        width: parent.width
                        visible: !deviceCard.isPc && deviceCard.online && deviceCard.proximity.length > 0
                            && deviceCard.awayControl
                        iconPath: StrokeIcons.location
                        title: qsTranslate("SettingsPage", "Mirroring and control: only while near")
                        description: qsTranslate("SettingsPage", "Set on %1. Covers app windows, files, photos, sending texts and calls too.").arg(deviceCard.name)
                        Button {
                            visible: AppController.canAskProximityOnPhone(deviceCard.deviceId)
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Ask on phone")
                            onClicked: AppController.askProximityOnPhone(deviceCard.deviceId)
                        }
                    }
                    // Its notifications, calls and music with no app open.
                    ListRow {
                        objectName: "iphoneBluetooth:" + deviceCard.deviceId
                        width: parent.width
                        visible: IphoneBluetooth.supported && deviceCard.device.os === Iphone.os
                        iconPath: StrokeIcons.bluetooth
                        title: qsTranslate("SettingsPage", "iPhone over Bluetooth (Preview)")
                        newKey: "iphone-bluetooth"
                        description: Iphone.bluetoothWords(deviceCard.deviceId)
                        Button {
                            readonly property bool isSet: IphoneBluetooth.revision >= 0 && IphoneBluetooth.view(deviceCard.deviceId).length > 0
                            objectName: "iphoneBluetoothOpen"
                            variant: "tonal"
                            size: "sm"
                            text: isSet ? qsTranslate("SettingsPage", "Open") : qsTranslate("SettingsPage", "Set up")
                            Accessible.name: qsTranslate("SettingsPage", "iPhone over Bluetooth (Preview)")
                            onClicked: IphoneBluetooth.open(deviceCard.deviceId)
                        }
                    }
                    // Waking its app over Bluetooth. The iPhone turns it on.
                    ListRow {
                        objectName: "doorbell:" + deviceCard.deviceId
                        width: parent.width
                        visible: deviceCard.device.os === Iphone.os
                        iconPath: Icons.ring
                        title: qsTranslate("SettingsPage", "Wake NectarLink on this iPhone (Preview)")
                        newKey: "iphone-doorbell"
                        description: Iphone.doorbellWords(deviceCard.deviceId)
                        Button {
                            objectName: "doorbellOff"
                            visible: Iphone.canWake(deviceCard.deviceId)
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Turn off")
                            onClicked: IphoneBluetooth.endDoorbell(deviceCard.deviceId)
                        }
                    }
                    ListRow {
                        id: hotspotRow
                        width: parent.width
                        // No app may turn an iPhone's hotspot on.
                        visible: !deviceCard.isPc && deviceCard.device.os !== Iphone.os
                        property string network: AppController.hotspotNetwork(deviceCard.deviceId)
                        iconPath: StrokeIcons.wifi
                        title: qsTranslate("SettingsPage", "Join this phone's hotspot")
                        description: Qt.platform.os === "osx"
                            ? qsTranslate("SettingsPage", "Not on macOS yet.")
                            : hotspotRow.network.length > 0
                            ? qsTranslate("SettingsPage", "When Instant Hotspot turns it on, this PC joins %1.").arg(hotspotRow.network)
                            : (Qt.platform.os === "linux"
                                ? qsTranslate("SettingsPage", "Join the phone's hotspot once from your system Wi-Fi list, then choose it here.")
                                : qsTranslate("SettingsPage", "Join the phone's hotspot once from Windows' Wi-Fi list, then choose it here."))
                        opacity: Qt.platform.os === "osx" ? 0.5 : 1.0
                        Button {
                            variant: "tonal"
                            size: "sm"
                            enabled: Qt.platform.os !== "osx"
                            text: qsTranslate("SettingsPage", "Choose network")
                            onClicked: {
                                    const sheet = hotspotSheet.load()
                                    sheet.deviceId = deviceCard.deviceId
                                    sheet.row = hotspotRow
                                    sheet.show()
                            }
                        }
                    }
                    // One Wi-Fi network for the phone (#1781). The switch is about both ways.
                    ListRow {
                        id: wifiRow
                        objectName: "wifiShareRow:" + deviceCard.deviceId
                        readonly property var sharing: {
                            try { return JSON.parse(WifiShare.phones || "{}")[deviceCard.deviceId] || ({}) } catch (e) { return ({}) }
                        }
                        readonly property bool open: Boolean(sharing.allowed) && sharing.blocked === ""
                        width: parent.width
                        visible: !deviceCard.isPc
                        iconPath: StrokeIcons.wifi
                        newKey: "share-wifi"
                        title: qsTranslate("SettingsPage", "Share Wi-Fi")
                        description: sharing.allowed && sharing.blocked
                            ? sharing.blocked
                            : qsTranslate("SettingsPage", "One network at a time, either way. You're asked each time.")
                        Row {
                            spacing: 12
                            Button {
                                objectName: "wifiShareOpen"
                                anchors.verticalCenter: parent.verticalCenter
                                variant: wifiRow.open ? "tonal" : "outline"
                                size: "sm"
                                enabled: wifiRow.open
                                text: qsTranslate("SettingsPage", "Share a network")
                                Accessible.name: qsTranslate("SettingsPage", "Share a Wi-Fi network with %1").arg(deviceCard.name)
                                onClicked: WifiShare.open(deviceCard.deviceId)
                            }
                            Toggle {
                                objectName: "wifiShareSwitch"
                                anchors.verticalCenter: parent.verticalCenter
                                label: qsTranslate("SettingsPage", "Wi-Fi sharing with %1").arg(deviceCard.name)
                                checked: Boolean(wifiRow.sharing.allowed)
                                onToggled: (on) => AppController.setDeviceToggle(deviceCard.deviceId, "wifi_share", on)
                            }
                        }
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.plus
                    title: qsTranslate("SettingsPage", "Pair a new device")
                    description: qsTranslate("SettingsPage", "A phone, a tablet or another PC.")
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Pair")
                        Accessible.name: qsTranslate("SettingsPage", "Pair a new device")
                        onClicked: page.pairRequested()
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.laptop
                    title: qsTranslate("SettingsPage", "This PC's name")
                    newKey: "own-name"
                    description: qsTranslate("SettingsPage", "What your other devices show. Leave it empty for %1.").arg(Preferences.hostName())
                    Rectangle {
                        width: 200
                        height: 32
                        radius: Theme.radiusSm
                        color: Theme.glass
                            ? (Theme.dark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(1, 1, 1, 0.50))
                            : Theme.surfaceContainerHighest
                        border.width: ownNameInput.activeFocus ? 2 : 1
                        border.color: ownNameInput.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
                        Field {
                            id: ownNameInput
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            verticalAlignment: TextInput.AlignVCenter
                            font.pixelSize: Theme.textPx(12)
                            maximumLength: 64
                            text: Preferences.ownName
                            Accessible.name: qsTranslate("SettingsPage", "This PC's name")
                            onEditingFinished: {
                                const name = text.trim()
                                if (name !== Preferences.ownName)
                                    Preferences.ownName = name
                                text = Qt.binding(() => Preferences.ownName)
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                width: parent.width
                                elide: Text.ElideRight
                                visible: Theme.hintShown(ownNameInput) && !ownNameInput.activeFocus
                                role: "bodySmall"
                                muted: true
                                text: Preferences.hostName()
                            }
                        }
                    }
                }
            }
        }
    }
}
