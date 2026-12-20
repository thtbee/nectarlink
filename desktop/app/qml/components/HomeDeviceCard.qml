// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home's phone card: its picture, name and connection, with Now playing beside
// them at Medium and Large.
HomeCardFrame {
    id: deviceFrame
    required property Item home
    required property HomeLayoutController arrange
    required property Item page
    required property HomePhoneControlsCard phoneControls
    required property HomeNicknameSheet nicknameSheet

    hero: true

    Column {
        width: parent.width
        spacing: 14

        // Small: one row.
        Item {
            width: parent.width
            height: Math.max(44, deviceRowText.implicitHeight, deviceRowActions.height)
            visible: deviceFrame.size === "s"
            Rectangle {
                id: deviceRowBadge
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                width: 40; height: 40
                radius: Theme.radiusMd
                color: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.12)
                Icon {
                    anchors.centerIn: parent
                    size: 24
                    name: Icons.phone
                    color: Theme.heroContent
                }
            }
            Column {
                id: deviceRowText
                anchors.left: deviceRowBadge.right
                anchors.leftMargin: 12
                anchors.right: deviceRowActions.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2
                Txt {
                    width: parent.width
                    role: "title"
                    color: Theme.heroContent
                    elide: Text.ElideRight
                    text: home.name
                }
                Txt {
                    width: parent.width
                    role: "bodySmall"
                    color: Theme.heroContent
                    opacity: 0.78
                    elide: Text.ElideRight
                    text: [home.linkText(), home.online ? home.batteryText() : ""].filter(s => s.length > 0).join(" · ")
                }
            }
            Row {
                id: deviceRowActions
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                Chip {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: home.reconnect
                    interactive: true
                    text: home.online ? qsTranslate("HomePage", "Disconnect") : qsTranslate("HomePage", "Stop reconnecting")
                    onClicked: AppController.setReconnect(home.deviceId, false)
                }
                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !home.online
                    variant: "tonal"
                    size: "sm"
                    text: home.reconnect ? qsTranslate("HomePage", "Troubleshoot") : qsTranslate("HomePage", "Reconnect")
                    onClicked: home.reconnect ? Diagnostics.runDoctor()
                                              : AppController.setReconnect(home.deviceId, true)
                }
            }
        }

        // Medium and Large: the picture and the details, with Now
        // playing beside them (under them when the card is narrow).
        HomeDeviceLayout {
            width: parent.width
            visible: deviceFrame.size !== "s"
            lineUpWith: topHeroRow
            player: HomePlayerPanel {
                width: parent.width
                media: home.media
                active: arrange.playerInDevice
                phoneVolume: phoneControls.state ? phoneControls.state.volume : 65
            }

            Item {
                id: topHeroRow
                width: parent.width
                height: Math.max(phoneArt.height, identityCol.height)

                // The phone's front, measured on the phone, in a fixed slot so the name
                // starts at the same place for every phone and tablet (#917).
                PhoneFront {
                    id: phoneArt
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    slotHeight: deviceFrame.width >= 480 ? 156 : 142
                    screenData: home.screenData
                    kind: home.kind
                    online: home.online
                    animate: home.canAnimateHero
                    deviceId: home.deviceId
                    accent: home.accent
                    // Settings › Appearance › Phone picture: the theme's
                    // look (""), the phone's wallpaper, or a custom one.
                    picture: PhonePicture.revision >= 0 ? PhonePicture.source(home.deviceId) : ""
                    cellBars: home.cellBars
                    cellType: home.cellType
                    wifiBars: home.wifiBars
                    battery: home.battery
                    charging: home.charging
                    // Only when charging, at the phone's own limit or low:
                    // never the battery text again.
                    statusText: batteryPill.text

                    BatteryPillText {
                        id: batteryPill
                        battery: home.battery
                        charging: home.charging
                        plugged: home.batteryPlugged.length > 0
                        chargeEta: page.formatChargeEta(home.batteryFullIn)
                        unplugAt: home.batteryUnplugAt
                        plugInAt: home.batteryPlugInAt
                    }
                }

                Column {
                    id: identityCol
                    anchors.left: phoneArt.right
                    anchors.leftMargin: 14
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6
                    Row {
                        width: parent.width
                        spacing: 6
                        Txt {
                            id: nameTxt
                            width: Math.min(implicitWidth, parent.width - editNicknameBtn.width - parent.spacing)
                            text: home.name
                            role: "displaySmall"
                            size: home.name.length > 14 ? 20 : (home.name.length > 10 ? 22 : 25)
                            fontSizeMode: Text.HorizontalFit
                            minimumPixelSize: 16
                            color: Theme.heroContent
                            elide: Text.ElideRight
                        }
                        IconButton {
                            id: editNicknameBtn
                            anchors.verticalCenter: nameTxt.verticalCenter
                            iconPath: Icons.edit
                            iconSize: Theme.iconXs
                            label: home.hasNickname ? qsTranslate("HomePage", "Change nickname") : qsTranslate("HomePage", "Set nickname")
                            onClicked: nicknameSheet.openFor(home.deviceId, home.name, home.rawName)
                        }
                    }
                    Txt {
                        width: parent.width
                        role: "body"
                        color: Theme.heroContent
                        opacity: 0.78
                        elide: Text.ElideRight
                        visible: text.length > 0
                        // The model is often a code (like "SM-X000"), so only the version.
                        text: home.osVersion.length > 0 ? qsTranslate("HomePage", "Android %1").arg(home.osVersion) : ""
                    }
                    Flow {
                        width: parent.width
                        spacing: 6
                        Chip {
                            objectName: "linkChip"
                            // Never wider than its column: a long one
                            // ends in "…" left of Now playing.
                            width: Math.min(implicitWidth, parent.width)
                            interactive: true
                            onClicked: Diagnostics.runDoctor()
                            iconPath: home.linkIcon()
                            text: home.linkText()
                            description: home.online && home.path === "usbnet"
                                         ? qsTranslate("HomePage", "Connected through the phone's USB tethering") : ""
                        }
                        // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                        Chip {
                            visible: home.online && home.reconnect
                            width: Math.min(implicitWidth, parent.width)
                            interactive: true
                            text: qsTranslate("HomePage", "Disconnect")
                            onClicked: AppController.setReconnect(home.deviceId, false)
                        }
                    }
                }
            }

            // Offline: what to do about it, on a row of its own
            // under the picture, as wide as the details. Beside
            // Now playing the name's column is too narrow for
            // them, and they ran into the player (#1366). A label
            // longer than the row ends in "…".
            Flow {
                objectName: "deviceOfflineActions"
                width: parent.width
                spacing: 8
                visible: !home.online
                // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                Chip {
                    objectName: "stopReconnectingChip"
                    visible: home.reconnect
                    width: Math.min(implicitWidth, parent.width)
                    interactive: true
                    text: qsTranslate("HomePage", "Stop reconnecting")
                    onClicked: AppController.setReconnect(home.deviceId, false)
                }
                Button {
                    objectName: "offlineActionButton"
                    width: Math.min(implicitWidth, parent.width)
                    variant: "tonal"
                    size: "sm"
                    text: home.reconnect ? qsTranslate("HomePage", "Troubleshoot") : qsTranslate("HomePage", "Reconnect")
                    onClicked: home.reconnect ? Diagnostics.runDoctor()
                                              : AppController.setReconnect(home.deviceId, true)
                }
            }

            // Large: battery and signal, spelled out.
            Column {
                width: parent.width
                spacing: 0
                visible: deviceFrame.size === "l"
                Repeater {
                    model: {
                        const rows = []
                        const battery = home.batteryText()
                        if (battery.length > 0)
                            rows.push({ label: qsTranslate("HomePage", "Battery"), value: battery })
                        if (home.cellBars >= 0)
                            rows.push({ label: qsTranslate("HomePage", "Mobile signal"),
                                        value: qsTranslate("HomePage", "%1 · %2 of 4 bars").arg(home.cellType.length > 0 ? home.cellType : qsTranslate("HomePage", "Cellular")).arg(home.cellBars) })
                        if (home.wifiBars >= 0)
                            rows.push({ label: qsTranslate("HomePage", "Wi‑Fi signal"), value: qsTranslate("HomePage", "%1 of 4 bars").arg(home.wifiBars) })
                        if (home.pairedAt > 0)
                            rows.push({ label: qsTranslate("HomePage", "Paired"),
                                        value: new Date(home.pairedAt * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat) })
                        return rows
                    }
                    delegate: Item {
                        id: detailRow
                        required property var modelData
                        required property int index
                        width: parent.width
                        height: 36
                        Accessible.role: Accessible.StaticText
                        Accessible.name: detailRow.modelData.label + ": " + detailRow.modelData.value
                        Rectangle {
                            width: parent.width
                            height: 1
                            visible: detailRow.index > 0
                            color: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.14)
                        }
                        // Beside the player the column is narrower: the
                        // label gives way to the value.
                        Txt {
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.max(0, parent.width - detailValue.implicitWidth - 12)
                            role: "bodySmall"
                            color: Theme.heroContent
                            opacity: 0.78
                            elide: Text.ElideRight
                            text: detailRow.modelData.label
                        }
                        Txt {
                            id: detailValue
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            weight: 600
                            color: Theme.heroContent
                            text: detailRow.modelData.value
                        }
                    }
                }
            }
        }
    }
}
