// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    // Pressed Reconnect: it says so for a moment, unless the phone is back first.
    readonly property bool reconnecting: tryAgain.running && !home.online
    // This PC was removed on the phone: only pairing again brings it back.
    readonly property bool removed: !home.online && home.reconnect && home.removedByPeer
    readonly property string linkLine: reconnecting ? qsTranslate("HomePage", "Looking for %1…").arg(home.name) : home.linkText()
    // An iPhone whose app isn't open: nothing to fix, only a word on when it's back.
    readonly property bool asleep: home.asleep && !removed && !reconnecting
    readonly property string asleepLine: Iphone.asleepNote(home.kind, home.deviceId)
    readonly property bool iphone: Iphone.is(home.deviceId)
    // Also after so long that it no longer counts as asleep.
    readonly property bool canWake: !home.online && home.reconnect && !removed && Iphone.canWake(home.deviceId)
    readonly property bool waking: canWake && Iphone.waking(home.deviceId)
    readonly property string removedLine: qsTranslate("HomePage", "Removed on %1. Pair again or remove it.").arg(home.name)

    Binding { target: deviceFrame.page; property: "pictureLoading"; value: phoneArt.pictureLoading }

    Timer { id: tryAgain; interval: 6000 }
    // The one offline action: Reconnect after a Disconnect, else Troubleshoot.
    readonly property string offlineAction: home.reconnect && !reconnecting ? qsTranslate("HomePage", "Troubleshoot")
                                                                            : qsTranslate("HomePage", "Reconnect")
    function runOfflineAction() {
        if (home.reconnect) {
            Diagnostics.runDoctor()
            return
        }
        tryAgain.restart()
        AppController.setReconnect(home.deviceId, true)
        AppController.syncNow()
    }
    // Stays paired, and stays disconnected until Reconnect (GitHub #48).
    function disconnect() {
        tryAgain.stop()
        AppController.setReconnect(home.deviceId, false)
    }

    Column {
        width: parent.width
        spacing: 14

        // Small: one row, or the actions under the name where they don't fit
        // beside it. Placed by numbers, mirrored in a right-to-left language.
        Item {
            id: deviceRow
            objectName: "deviceRow"
            width: parent.width
            visible: deviceFrame.size === "s"
            readonly property bool inline: width >= deviceRowText.start + 140 + 12 + deviceRowActions.natural
            readonly property real rowHeight: Math.max(44, deviceRowText.implicitHeight, inline ? deviceRowActions.height : 0)
            height: inline ? rowHeight : rowHeight + 8 + deviceRowActions.height
            function at(x, w) { return LayoutMirroring.enabled ? width - x - w : x }
            Rectangle {
                id: deviceRowBadge
                x: deviceRow.at(0, width)
                y: Math.round((deviceRow.rowHeight - height) / 2)
                width: 40; height: 40
                radius: Theme.radiusMd
                color: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.12)
                Icon {
                    anchors.centerIn: parent
                    size: Theme.iconLg
                    name: Icons.phone
                    color: Theme.heroContent
                }
            }
            Column {
                id: deviceRowText
                objectName: "deviceRowText"
                readonly property real start: deviceRowBadge.width + 12
                width: Math.max(0, deviceRow.width - start - (deviceRow.inline ? deviceRowActions.width + 12 : 0))
                x: deviceRow.at(start, width)
                y: Math.round((deviceRow.rowHeight - height) / 2)
                spacing: 2
                Txt {
                    width: parent.width
                    role: "title"
                    color: Theme.heroContent
                    // In full: a second line before anything is cut.
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    text: home.name
                }
                Txt {
                    width: parent.width
                    role: "bodySmall"
                    color: Theme.heroContent
                    opacity: 0.78
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                    text: deviceFrame.removed ? deviceFrame.removedLine
                        : deviceFrame.asleep ? [deviceFrame.linkLine, Iphone.onBluetooth(home.deviceId) ? home.batteryText() : "",
                                                deviceFrame.asleepLine].filter(s => s.length > 0).join(" · ")
                        : [deviceFrame.linkLine, home.online ? home.batteryText() : ""].filter(s => s.length > 0).join(" · ")
                }
            }
            Flow {
                id: deviceRowActions
                objectName: "deviceRowActions"
                // The width of all of them in one row.
                readonly property real natural: (rowWake.visible ? rowWake.implicitWidth : 0)
                    + (rowDisconnect.visible ? rowDisconnect.implicitWidth : 0)
                    + (rowOffline.visible ? rowOffline.implicitWidth : 0)
                    + (rowDisconnect.visible && rowOffline.visible ? spacing : 0)
                width: deviceRow.inline ? Math.ceil(natural) : deviceRow.width
                x: deviceRow.at(deviceRow.width - width, width)
                y: deviceRow.inline ? Math.round((deviceRow.rowHeight - height) / 2) : deviceRow.rowHeight + 8
                spacing: 6
                // The offline button goes at the end that stays put as the other one
                // comes and goes (see deviceOfflineActions): the outer end of the row
                // beside the name, the start of a row of its own under it.
                layoutDirection: deviceRow.inline ? Qt.RightToLeft : Qt.LeftToRight
                Button {
                    id: rowWake
                    objectName: "rowWakeButton"
                    visible: deviceFrame.canWake
                    width: Math.min(implicitWidth, deviceRow.width)
                    variant: "tonal"
                    size: "sm"
                    busy: deviceFrame.waking
                    text: qsTranslate("HomePage", "Wake")
                    onClicked: IphoneBluetooth.wake(home.deviceId, false)
                }
                Button {
                    id: rowOffline
                    objectName: "rowOfflineButton"
                    visible: !home.online && !deviceFrame.asleep
                    width: Math.min(implicitWidth, deviceRow.width)
                    variant: "tonal"
                    size: "sm"
                    busy: deviceFrame.reconnecting
                    text: deviceFrame.offlineAction
                    onClicked: deviceFrame.runOfflineAction()
                }
                Chip {
                    id: rowDisconnect
                    visible: home.reconnect && !deviceFrame.asleep
                    width: Math.min(implicitWidth, deviceRow.width)
                    interactive: true
                    restColor: Theme.surfaceContainerHigh
                    text: home.online ? qsTranslate("HomePage", "Disconnect") : qsTranslate("HomePage", "Stop reconnecting")
                    onClicked: deviceFrame.disconnect()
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
                    screenData: deviceFrame.iphone ? Iphone.screen(home.screenData, home.model, home.kind) : home.screenData
                    kind: home.kind
                    online: home.online
                    animate: home.canAnimateHero && visible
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
                            objectName: "deviceName"
                            readonly property real room: parent.width - editNicknameBtn.width - parent.spacing
                            // Smaller first, then a second line, before any of it is cut.
                            readonly property bool twoLines: nameAtSmallest.implicitWidth > room
                            width: Math.min(implicitWidth, room)
                            text: home.name
                            role: "displaySmall"
                            size: twoLines ? nameAtSmallest.size : (home.name.length > 14 ? 20 : (home.name.length > 10 ? 22 : 25))
                            fontSizeMode: twoLines ? Text.FixedSize : Text.HorizontalFit
                            minimumPixelSize: nameAtSmallest.drawnSize
                            wrapMode: twoLines ? Text.Wrap : Text.NoWrap
                            maximumLineCount: 2
                            color: Theme.heroContent
                            elide: Text.ElideRight
                        }
                        Txt {
                            id: nameAtSmallest
                            visible: false
                            role: "displaySmall"
                            // Smaller still, down to 12, for a word that would be broken in two.
                            readonly property int unbroken: Math.floor(longestWord.drawnSize * (nameTxt.room - 3) / Math.max(1, longestWord.implicitWidth))
                            size: longestWord.implicitWidth > nameTxt.room && unbroken >= 12 ? unbroken / Theme.textScale : 16
                            text: home.name
                        }
                        Txt {
                            id: longestWord
                            visible: false
                            role: "displaySmall"
                            size: 16
                            text: home.name.split(/\s+/).reduce((a, b) => b.length > a.length ? b : a, "")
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
                        text: home.osVersion.length === 0 ? ""
                            : deviceFrame.iphone ? (home.kind === "tablet" ? "iPadOS " : "iOS ") + Format.digits(home.osVersion)
                            : qsTranslate("HomePage", "Android %1").arg(Format.digits(home.osVersion))
                    }
                    // As wide as the chip's text gets while the delay changes, so the chip
                    // doesn't change its look with every number.
                    Txt {
                        id: linkWidest
                        visible: false
                        role: "label"
                        text: home.online ? home.linkText(home.rttMs < 1 || home.rttMs >= 1000 ? 0 : home.rttMs < 100 ? 88 : 888)
                                          : deviceFrame.linkLine
                    }
                    Flow {
                        width: parent.width
                        spacing: 6
                        Chip {
                            objectName: "linkChip"
                            restColor: Theme.surfaceContainerHigh
                            // Never wider than its column, left of Now playing: without
                            // room its icon goes first, then all but the word.
                            readonly property real room: parent.width - 24
                            readonly property bool whole: deviceFrame.reconnecting || linkWidest.implicitWidth <= room
                            readonly property real iconRoom: 6 + (Theme.graphite ? Theme.iconXs : Theme.iconSm)
                            width: Math.min(implicitWidth, parent.width)
                            interactive: true
                            onClicked: Diagnostics.runDoctor()
                            iconPath: !whole || deviceFrame.reconnecting || linkWidest.implicitWidth + iconRoom <= room
                                      ? home.linkIcon() : ""
                            text: whole ? deviceFrame.linkLine : home.linkWord()
                            description: home.online && home.path === "usbnet"
                                         ? qsTranslate("HomePage", "Connected through the phone's USB tethering")
                                         : whole ? "" : deviceFrame.linkLine
                        }
                        // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                        Chip {
                            visible: home.online && home.reconnect
                            restColor: Theme.surfaceContainerHigh
                            width: Math.min(implicitWidth, parent.width)
                            interactive: true
                            text: qsTranslate("HomePage", "Disconnect")
                            onClicked: deviceFrame.disconnect()
                        }
                    }
                }
            }

            Txt {
                objectName: "removedNote"
                width: parent.width
                visible: deviceFrame.removed || deviceFrame.asleep
                role: "body"
                color: Theme.heroContent
                opacity: 0.78
                wrapMode: Text.Wrap
                elide: Text.ElideNone
                text: deviceFrame.removed ? deviceFrame.removedLine : deviceFrame.asleepLine
            }

            // Asleep, with its doorbell set up: opened from here.
            Flow {
                objectName: "deviceAsleepActions"
                width: parent.width
                spacing: 8
                visible: deviceFrame.canWake
                Button {
                    objectName: "wakeButton"
                    width: Math.min(implicitWidth, parent.width)
                    variant: "tonal"
                    size: "sm"
                    busy: deviceFrame.waking
                    text: qsTranslate("HomePage", "Wake")
                    onClicked: IphoneBluetooth.wake(home.deviceId, false)
                }
                Button {
                    objectName: "wakeRingButton"
                    width: Math.min(implicitWidth, parent.width)
                    variant: "text"
                    size: "sm"
                    enabled: !deviceFrame.waking
                    text: qsTranslate("HomePage", "Find phone")
                    onClicked: IphoneBluetooth.wake(home.deviceId, true)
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
                visible: !home.online && !deviceFrame.asleep
                // First, so it stays where it is when Stop reconnecting comes and goes:
                // the other way round each took the other's place under the pointer, and
                // clicking again undid the click before (#1688).
                Button {
                    objectName: "offlineActionButton"
                    width: Math.min(implicitWidth, parent.width)
                    variant: "tonal"
                    size: "sm"
                    busy: deviceFrame.reconnecting
                    text: deviceFrame.offlineAction
                    onClicked: deviceFrame.runOfflineAction()
                }
                // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                Chip {
                    objectName: "stopReconnectingChip"
                    restColor: Theme.surfaceContainerHigh
                    visible: home.reconnect
                    width: Math.min(implicitWidth, parent.width)
                    interactive: true
                    text: qsTranslate("HomePage", "Stop reconnecting")
                    onClicked: deviceFrame.disconnect()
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
                            Accessible.ignored: true
                            text: detailRow.modelData.label
                        }
                        Txt {
                            id: detailValue
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            weight: 600
                            color: Theme.heroContent
                            Accessible.ignored: true
                            text: detailRow.modelData.value
                        }
                    }
                }
            }
        }
    }
}
