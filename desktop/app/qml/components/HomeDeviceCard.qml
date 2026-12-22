// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home's phone card, the page's hero: the phone's picture, its name in full,
// one line on how it's connected, and the main actions. Mirror screen leads
// while it's connected and Reconnect while it isn't; the rest is behind the
// three dots. Small is one row, Large adds the details. The actions sit under
// the name, or across the card where it's narrow.
HomeCardFrame {
    id: deviceFrame
    required property Item home
    required property HomeLayoutController arrange
    required property Item page
    required property HomeQuickActionsCard quickActions
    required property HomeNicknameSheet nicknameSheet

    hero: true
    readonly property bool small: size === "s"
    readonly property bool canMirror: quickActions.tileAvailable("mirror")
    // Pressed Reconnect: it says so for a moment, unless the phone is back first.
    readonly property bool reconnecting: tryAgain.running && !home.online

    Timer { id: tryAgain; interval: 6000 }
    function reconnect() {
        tryAgain.restart()
        // Stays paired, and stays disconnected until Reconnect (GitHub #48).
        if (!home.reconnect)
            AppController.setReconnect(home.deviceId, true)
        AppController.syncNow()
    }

    // Behind the three dots: what the buttons don't show.
    function moreEntries() {
        const out = []
        const files = quickActions.tileAvailable("sendFiles")
        if (small && files)
            out.push({ key: "sendFiles", label: qsTranslate("HomePage", "Send files"), icon: Icons.send })
        if (files)
            out.push({ key: "sendFolder", label: qsTranslate("HomePage", "Send a folder"), icon: Icons.folder })
        if (!sendClipboard.visible && quickActions.tileAvailable("sendClipboard"))
            out.push({ key: "sendClipboard", label: qsTranslate("HomePage", "Send clipboard"), icon: Icons.clipboard })
        if (Preferences.clipboardHistory)
            out.push({ key: "clipboardHistory", label: qsTranslate("HomePage", "Clipboard history"), icon: Icons.clipboardList })
        if (home.feature("mirroring.app_windows").state === "available")
            out.push({ key: "openApp", label: qsTranslate("HomePage", "Open an app"), icon: Icons.apps })
        if (out.length > 0)
            out.push({ separator: true })
        out.push({ key: "nickname", icon: Icons.edit,
                   label: home.hasNickname ? qsTranslate("HomePage", "Change nickname") : qsTranslate("HomePage", "Set nickname") })
        if (!troubleshoot.visible)
            out.push({ key: "doctor", label: qsTranslate("HomePage", "Check the connection"), icon: home.linkIcon() })
        if (home.reconnect)
            out.push({ key: "disconnect", icon: Icons.unlink,
                       label: home.online ? qsTranslate("HomePage", "Disconnect") : qsTranslate("HomePage", "Stop reconnecting") })
        return out
    }
    function runMore(key) {
        switch (key) {
        case "sendFiles":
        case "sendFolder":
        case "sendClipboard":
        case "openApp": quickActions.run(key); break
        case "clipboardHistory": quickActions.runSide("sendClipboard", null); break
        case "nickname": nicknameSheet.openFor(home.deviceId, home.name, home.rawName); break
        case "doctor": Diagnostics.runDoctor(); break
        case "disconnect": AppController.setReconnect(home.deviceId, false); break
        }
    }

    Column {
        width: parent.width
        spacing: 16

        // ---- The picture, the name and the actions ----
        // Placed by numbers, mirrored in a right-to-left language: nothing
        // here has anchors that switch with the width.
        Item {
            id: hero
            objectName: "heroRow"
            width: parent.width
            readonly property real leadWidth: deviceFrame.small ? badge.width : phoneArt.width
            readonly property real leadHeight: deviceFrame.small ? badge.height : phoneArt.height
            readonly property real textX: leadWidth + (deviceFrame.small ? 12 : 18)
            // One row at Small: the actions at the end of it.
            readonly property bool inline: deviceFrame.small && width >= textX + 180 + 16 + actions.natural
            // Under the name, beside the picture; else across the card.
            readonly property bool beside: !deviceFrame.small && width - textX >= 300
            readonly property real textBlock: words.height + (beside ? 14 + actions.height : 0)
            // Not "top": every Item has one, its anchor line.
            readonly property real rowHeight: Math.max(leadHeight, textBlock, inline ? actions.height : 0)
            height: inline || beside ? rowHeight : rowHeight + 14 + actions.height
            function at(x, w) { return LayoutMirroring.enabled ? width - x - w : x }

            Rectangle {
                id: badge
                visible: deviceFrame.small
                x: hero.at(0, width)
                y: Math.round((hero.rowHeight - height) / 2)
                width: 44; height: 44
                radius: Theme.radiusMd
                color: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.12)
                Icon {
                    anchors.centerIn: parent
                    size: Theme.iconLg
                    name: Icons.phone
                    color: Theme.heroContent
                }
            }

            // The phone's front, measured on the phone, in a fixed slot so the name
            // starts at the same place for every phone and tablet (#917).
            PhoneFront {
                id: phoneArt
                visible: !deviceFrame.small
                x: hero.at(0, width)
                y: Math.round((hero.rowHeight - height) / 2)
                slotHeight: deviceFrame.width >= 480 ? 142 : 122
                screenData: home.screenData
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
                id: words
                objectName: "deviceInfo"
                width: Math.max(0, hero.width - hero.textX - (hero.inline ? actions.width + 16 : 0))
                x: hero.at(hero.textX, width)
                y: Math.round((hero.rowHeight - hero.textBlock) / 2)
                spacing: 4
                Txt {
                    objectName: "deviceName"
                    width: parent.width
                    role: deviceFrame.small ? "title" : "headline"
                    color: Theme.heroContent
                    text: home.name
                    // In full: a second line before anything is cut.
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                }
                Txt {
                    objectName: "linkLine"
                    width: parent.width
                    role: deviceFrame.small ? "bodySmall" : "body"
                    color: Theme.heroContent
                    opacity: 0.82
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                    text: deviceFrame.reconnecting ? qsTranslate("HomePage", "Looking for %1…").arg(home.name) : home.statusLine()
                }
            }

            Flow {
                id: actions
                objectName: "deviceActions"
                // The width of all of them in one row.
                readonly property real natural: {
                    let total = 0
                    for (const item of children) {
                        if (item.visible)
                            total += item.width + (total > 0 ? spacing : 0)
                    }
                    return Math.ceil(total)
                }
                spacing: 8
                width: hero.inline ? natural : hero.beside ? hero.width - hero.textX : hero.width
                x: hero.inline ? hero.at(hero.width - width, width) : hero.beside ? hero.at(hero.textX, width) : 0
                y: hero.inline ? Math.round((hero.rowHeight - height) / 2)
                    : hero.beside ? words.y + words.height + 14 : hero.rowHeight + 14

                // ---- Connected ----
                Button {
                    objectName: "heroMirror"
                    visible: home.online
                    enabled: deviceFrame.canMirror
                    iconPath: Icons.mirror
                    text: qsTranslate("HomePage", "Mirror screen")
                    onClicked: quickActions.run("mirror")
                }
                // What unlocks it, where the phone or its settings don't allow it.
                LockChip {
                    objectName: "heroMirrorLock"
                    visible: home.online && !deviceFrame.canMirror && label.length > 0
                    height: 40
                    feature: quickActions.tileFeature("mirror")
                    maxWidth: hero.width
                }
                // ---- Not connected ----
                Button {
                    objectName: "heroReconnect"
                    visible: !home.online
                    busy: deviceFrame.reconnecting
                    iconPath: Icons.refresh
                    text: qsTranslate("HomePage", "Reconnect")
                    onClicked: deviceFrame.reconnect()
                }
                Button {
                    id: troubleshoot
                    objectName: "heroTroubleshoot"
                    visible: !home.online && !deviceFrame.small
                    variant: "text"
                    text: qsTranslate("HomePage", "Troubleshoot")
                    onClicked: Diagnostics.runDoctor()
                }
                // ---- Either way: what's sent offline waits for the phone ----
                Button {
                    objectName: "heroSendFiles"
                    visible: !deviceFrame.small && quickActions.tileAvailable("sendFiles")
                    variant: "tonal"
                    tonalColor: Theme.heroTonal
                    iconPath: Icons.send
                    text: qsTranslate("HomePage", "Send files")
                    onClicked: quickActions.run("sendFiles")
                }
                Button {
                    id: sendClipboard
                    objectName: "heroSendClipboard"
                    visible: !deviceFrame.small && home.online && quickActions.tileAvailable("sendClipboard")
                    variant: "tonal"
                    tonalColor: Theme.heroTonal
                    iconPath: Icons.clipboard
                    text: qsTranslate("HomePage", "Send clipboard")
                    onClicked: quickActions.run("sendClipboard")
                }
                IconButton {
                    id: moreButton
                    objectName: "heroMore"
                    width: 40; height: 40
                    tonal: true
                    tonalColor: Theme.heroTonal
                    iconPath: Icons.more
                    label: qsTranslate("HomePage", "More for %1").arg(home.name)
                    onClicked: page.openPhoneMenu(deviceFrame, moreButton, Theme.focusVisible(moreButton))
                }
            }
        }

        // ---- Large: battery and signal, spelled out ----
        // Two columns of them where there's room.
        Flow {
            id: details
            width: parent.width
            visible: deviceFrame.size === "l"
            readonly property int columns: width >= 560 ? 2 : 1
            spacing: 0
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
                    // The model is often a code (like "SM-X000"), so only the version.
                    if (home.osVersion.length > 0)
                        rows.push({ label: qsTranslate("HomePage", "System"), value: qsTranslate("HomePage", "Android %1").arg(home.osVersion) })
                    if (home.pairedAt > 0)
                        rows.push({ label: qsTranslate("HomePage", "Paired"),
                                    value: new Date(home.pairedAt * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat) })
                    return rows
                }
                delegate: Item {
                    id: detailRow
                    required property var modelData
                    required property int index
                    // The first column's rows keep a gap before the second.
                    readonly property bool first: index % details.columns === 0
                    readonly property real gap: details.columns > 1 && first ? 28 : 0
                    width: Math.floor(details.width / details.columns)
                    height: 36
                    Accessible.role: Accessible.StaticText
                    Accessible.name: detailRow.modelData.label + ": " + detailRow.modelData.value
                    Rectangle {
                        anchors.left: parent.left
                        width: parent.width - detailRow.gap
                        height: 1
                        color: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.14)
                    }
                    Txt {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.max(0, parent.width - detailRow.gap - detailValue.width - 12)
                        role: "bodySmall"
                        color: Theme.heroContent
                        opacity: 0.82
                        Accessible.ignored: true
                        text: detailRow.modelData.label
                    }
                    Txt {
                        id: detailValue
                        anchors.right: parent.right
                        anchors.rightMargin: detailRow.gap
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
