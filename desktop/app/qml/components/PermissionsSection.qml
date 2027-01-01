// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Permissions (#293): what each paired device allows, and what
// this PC needs. A device's card has its power level (Android's), the
// permissions it hasn't allowed, then its own switches for this PC that
// are off, and everything allowed folded into one row. Read-only: those
// are granted on the device, so each has Ask on phone. This PC's own
// switches for each device are in the features, never here.
Column {
    id: section
    property var logic
    spacing: Theme.gutter

    // The device's own switches for this PC that Permissions lists.
    function allowKeysFor(role, deviceId) {
        if (role === "pc")
            return ["clipboard", "clipboard_receive"]
        // An iPhone has no switch for what it can't do.
        const needs = { storage: "files.browse_phone", mic: "media.phone_mic", unlock: "device.unlock" }
        return logic.allowKeys.filter(k => !needs[k] || AppController.capsRevision < 0
            || !Iphone.out(AppController.featureState(deviceId, needs[k])))
    }

    Glides {}
    Repeater {
        // By ID: a phone coming near or going would otherwise make its card,
        // unfolded and focused as it may be, again.
        model: SyncModel { rows: section.logic ? section.logic.deviceIds.split(",") : [] }
        delegate: Card {
            id: card
            // The device's ID.
            required property string rid
            readonly property var device: section.logic.device(rid) || ({})
            readonly property string deviceId: rid
            readonly property string deviceName: device.name || ""
            readonly property string role: device.role || ""
            readonly property bool online: Boolean(device.online)
            readonly property var perms: section.logic.permissionsOf(deviceId)
            readonly property bool canAsk: online && Boolean(perms.canAsk)
            readonly property var missing: (perms.permissions || []).filter(p => !p.allowed)
            readonly property var granted: (perms.permissions || []).filter(p => p.allowed)
            readonly property var allowSet: perms.allows === null || perms.allows === undefined ? null : perms.allows
            readonly property var notAllowed: allowSet === null ? []
                : section.allowKeysFor(role, deviceId).filter(k => allowSet.indexOf(k) < 0)
            readonly property var allowed: allowSet === null ? []
                : section.allowKeysFor(role, deviceId).filter(k => allowSet.indexOf(k) >= 0)
            property bool showAllowed: false
            width: parent.width

            Accessible.role: Accessible.Grouping
            Accessible.name: deviceName

            // A phone that can't be asked from here: said once, at the top.
            readonly property bool changedThere: online && !perms.canAsk
                && (missing.length > 0 || notAllowed.length > 0 || (perms.power || "") === "basic" || perms.power === "assist")

            function askShown(what) {
                return canAsk && !section.logic.wasAsked(deviceId, what)
            }

            function askNote(what) {
                if (section.logic.wasAsked(deviceId, what))
                    return qsTr("Sent. Finish on %1.").arg(deviceName)
                return ""
            }

            Column {
                width: parent.width
                spacing: 4

                Glides {}
                Row {
                    width: parent.width
                    spacing: 12
                    bottomPadding: 4
                    Avatar {
                        strokeIconPath: card.role === "tablet" ? StrokeIcons.settingsTablet
                            : card.role === "pc" ? StrokeIcons.settingsPc : StrokeIcons.settingsPhone
                        emphasized: card.online
                    }
                    Column {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - 48
                        Txt { width: parent.width; text: card.deviceName; role: "title"; elide: Text.ElideRight }
                        Row {
                            anchors.left: parent.left
                            spacing: 6
                            StatusDot {
                                anchors.verticalCenter: parent.verticalCenter
                                online: card.online
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                text: card.online ? qsTr("Connected") : Iphone.awayWord(card.deviceId, qsTr("Not connected"))
                                role: "bodySmall"
                                muted: true
                            }
                        }
                    }
                }

                Txt {
                    objectName: "changedThere"
                    visible: card.changedThere
                    width: parent.width
                    bottomPadding: 8
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                    text: qsTr("To change these, open NectarLink on %1.").arg(card.deviceName)
                }

                // Power level: Basic is a choice, so it's never a problem here.
                Column {
                    visible: card.role !== "pc" && section.logic.powerName(card.perms.power || "").length > 0
                    width: parent.width
                    Divider { width: parent.width }
                    ListRow {
                        width: parent.width
                        iconPath: StrokeIcons.settingsShield
                        title: qsTr("Power level")
                        description: section.logic.powerName(card.perms.power || "")
                        reason: card.askNote("power")
                        reasonMuted: true
                        Button {
                            objectName: "ask:power"
                            visible: card.askShown("power")
                            variant: "text"
                            size: "sm"
                            text: qsTr("Change on phone")
                            onClicked: section.logic.ask(card.deviceId, "power")
                        }
                    }
                }

                Repeater {
                    model: SyncModel { rows: card.missing.map(p => p.id) }
                    delegate: Column {
                        id: missingRow
                        required property string rid
                        width: parent.width
                        Divider { width: parent.width }
                        ListRow {
                            objectName: "missing:" + missingRow.rid
                            width: parent.width
                            iconPath: StrokeIcons.settingsWarning
                            title: section.logic.permissionName(missingRow.rid)
                            description: qsTr("Not allowed on %1").arg(card.deviceName)
                            reason: card.askNote("permission:" + missingRow.rid)
                            reasonMuted: true
                            Button {
                                objectName: "ask:permission:" + missingRow.rid
                                visible: card.askShown("permission:" + missingRow.rid)
                            variant: "text"
                            size: "sm"
                            text: section.logic.askLabel(card.role)
                            onClicked: section.logic.ask(card.deviceId, "permission:" + missingRow.rid)
                        }
                        }
                    }
                }

                Column {
                    visible: card.notAllowed.length > 0
                    width: parent.width
                    Glides {}
                    Divider { width: parent.width }
                    Txt {
                        width: parent.width
                        topPadding: 10
                        bottomPadding: 2
                        role: "label"
                        muted: true
                        text: qsTr("Not allowed for this PC")
                    }
                    Repeater {
                        model: SyncModel { rows: card.notAllowed }
                        delegate: ListRow {
                            id: offRow
                            required property string rid
                            objectName: "off:" + rid
                            width: parent.width
                            iconPath: StrokeIcons.settingsLock
                            title: section.logic.allowName(rid)
                            description: qsTr("Off on %1").arg(card.deviceName)
                            reason: card.askNote("allow:" + rid)
                            reasonMuted: true
                            Button {
                                objectName: "ask:allow:" + offRow.rid
                                visible: card.askShown("allow:" + offRow.rid)
                            variant: "text"
                            size: "sm"
                            text: section.logic.askLabel(card.role)
                            onClicked: section.logic.ask(card.deviceId, "allow:" + offRow.rid)
                        }
                        }
                    }
                }

                // Everything allowed, folded into one row.
                Column {
                    readonly property int count: card.granted.length + card.allowed.length
                    visible: count > 0
                    width: parent.width
                    Glides {}
                    Divider { width: parent.width }
                    ListRow {
                        id: allowedRow
                        width: parent.width
                        iconPath: StrokeIcons.check
                        title: parent.count === 1 ? qsTr("1 more allowed") : qsTr("%n more allowed", "", parent.count)
                        Button {
                            variant: "text"
                            size: "sm"
                            text: card.showAllowed ? qsTr("Hide") : qsTr("Show")
                            Accessible.name: card.showAllowed ? qsTr("Hide what's allowed") : qsTr("Show what's allowed")
                            onClicked: card.showAllowed = !card.showAllowed
                        }
                    }
                    Column {
                        visible: card.showAllowed
                        width: parent.width
                        leftPadding: 34
                        bottomPadding: 8
                        spacing: 4
                        Repeater {
                            model: card.granted.map(p => section.logic.permissionName(p.id))
                                .concat(card.allowed.map(k => section.logic.allowName(k)))
                            delegate: Txt {
                                required property string modelData
                                width: parent.width - 34
                                role: "bodySmall"
                                muted: true
                                wrapMode: Text.WordWrap
                                text: modelData
                            }
                        }
                    }
                }
            }
        }
    }

    // This PC's own prerequisites.
    Card {
        id: pcCard
        objectName: "pcCard"
        readonly property bool showCamera: Qt.platform.os === "windows"
        readonly property bool showUnlock: Qt.platform.os === "windows" && AppController.unlockNeedsProgramFiles()
        property bool onMac: Qt.platform.os === "osx"
        // Looked at again when the user is back from System Settings.
        property bool controlAllowed: AppController.accessibilityGranted()
        Connections {
            target: Qt.application
            function onStateChanged() { pcCard.controlAllowed = AppController.accessibilityGranted() }
        }
        width: parent.width
        Column {
            width: parent.width
            spacing: 4
            Row {
                width: parent.width
                spacing: 12
                bottomPadding: 4
                Avatar { strokeIconPath: StrokeIcons.settingsLaptop }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 48
                    text: qsTr("This PC")
                    role: "title"
                    elide: Text.ElideRight
                }
            }
            Column {
                visible: pcCard.showCamera
                width: parent.width
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.settingsCamera
                    title: qsTr("Virtual camera add-on")
                    description: Webcam.addonRegistered
                        ? qsTr("Registered for Zoom, Teams and Meet.")
                        : Webcam.addonNeedsProgramFiles && Updater.onlyMe
                        ? qsTranslate("SettingsPage", "Needs NectarLink installed for everyone on this PC. Your settings and pairings stay.")
                        : Webcam.addonNeedsProgramFiles
                        ? qsTr("Needs NectarLink in Program Files, its default folder. Reinstall it there; your settings and pairings stay.")
                        : qsTr("One-time setup (admin required) for Zoom, Teams and Meet.")
                    Row {
                        spacing: 12
                        Spinner {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Webcam.addonBusy
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: !Webcam.addonRegistered && Updater.onlyMe
                            variant: "tonal"
                            size: "sm"
                            enabled: !Updater.updateBusy
                            text: qsTranslate("SettingsPage", "Install for everyone…")
                            onClicked: Updater.installForEveryone()
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: !Webcam.addonRegistered && !Updater.onlyMe
                            variant: "tonal"
                            size: "sm"
                            enabled: !Webcam.addonBusy && !Webcam.addonNeedsProgramFiles
                            text: qsTr("Set up")
                            onClicked: Webcam.setupAddon()
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Webcam.addonRegistered
                            role: "bodySmall"
                            muted: true
                            text: qsTr("Ready")
                        }
                    }
                }
            }
            Column {
                visible: pcCard.showUnlock
                width: parent.width
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.settingsLock
                    title: qsTr("Unlock this PC with the phone")
                    description: Updater.onlyMe
                        ? qsTranslate("SettingsPage", "Needs NectarLink installed for everyone on this PC. Your settings and pairings stay.")
                        : qsTr("Needs NectarLink in Program Files, its default folder. Reinstall it there; your settings and pairings stay.")
                    Button {
                        visible: Updater.onlyMe
                        variant: "tonal"
                        size: "sm"
                        enabled: !Updater.updateBusy
                        text: qsTranslate("SettingsPage", "Install for everyone…")
                        onClicked: Updater.installForEveryone()
                    }
                }
            }
            Column {
                visible: pcCard.onMac
                width: parent.width
                Divider { width: parent.width }
                ListRow {
                    objectName: "macControlRow"
                    width: parent.width
                    iconPath: StrokeIcons.settingsShield
                    title: qsTranslate("SettingsPage", "Mouse and keyboard permission")
                    description: pcCard.controlAllowed
                        ? qsTranslate("SettingsPage", "Allowed. Other devices can move this Mac's pointer and type here.") : ""
                    Button {
                        objectName: "macControlAllow"
                        visible: !pcCard.controlAllowed
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Allow…")
                        onClicked: AppController.openAccessibilitySettings()
                    }
                }
            }
            Txt {
                visible: !pcCard.showCamera && !pcCard.showUnlock && !pcCard.onMac
                width: parent.width
                topPadding: 4
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Nothing to set up on this PC.")
            }
        }
    }
}
