// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A feature's device cards in Settings (#293): one card per paired device
// the feature applies to, with that device's switches for it on this PC.
// A switch the device hasn't allowed yet is greyed with a button under it
// that asks the device ("Allow Camera on Pixel 9"), or the reason when it
// can't be asked; a pair it can't work on gets one quiet
// line instead of a dead switch. Every state comes from the capability
// matrix through SettingsLogic.
Column {
    id: cards
    property var logic
    // The switches: { toggle, feature, pcFeature, title, description,
    // icon, kinds, platforms, newKey, anyFeature, whileOn }. `feature` (or a list of
    // them) is read for a phone or tablet, `pcFeature` for another PC; a
    // list needs all of its features, or with `anyFeature` any one of them.
    // `kinds` are the device roles the row is for. A `whileOn` row shows only
    // while its switch is on: to turn it off, never to offer it.
    property var rows: []
    // Which roles get a card at all, also with no row for them (an extra).
    property var kinds: ["phone", "tablet", "pc"]
    // More for each device's card, under its switches. Its parent is the
    // card's Loader: read parent.deviceId, deviceName, role and online.
    property Component extra: null
    // Which roles get `extra`; another role's card shows only with a row of its own.
    property var extraKinds: kinds
    // The Android permissions the feature uses, for the line under the
    // cards when nothing is missing ("Uses Contacts and Phone on your phones").
    property var uses: []
    signal openPermissions()

    readonly property var shown: {
        const all = logic ? logic.devices : []
        return all.filter(d => kinds.indexOf(d.role) >= 0)
    }
    // The cards, by device ID: a string, so a name, connection or switch
    // changing doesn't make the cards (and their switches) again. A switch
    // made again would appear in its new state with no slide and drop the
    // keyboard focus.
    readonly property string shownIds: shown.map(d => d.id).join(",")

    spacing: Theme.gutter

    // A missing permission anywhere hides the Uses line: the reason lines say it.
    readonly property bool anyMissing: {
        if (!logic) return false
        void logic.revision
        for (let d = 0; d < shown.length; d++)
            for (let r = 0; r < rows.length; r++) {
                if (!logic.applies(rows[r], shown[d].role)) continue
                const b = logic.rowBlocker(rows[r], shown[d].id, shown[d].name, shown[d].role)
                if (b && (b.kind === "permission" || b.kind === "power")) return true
            }
        return false
    }

    Txt {
        visible: cards.logic !== null && cards.logic !== undefined && cards.logic.devices.length === 0
        width: parent.width
        role: "bodySmall"
        muted: true
        wrapMode: Text.WordWrap
        text: qsTr("Pair a device to use this")
    }

    Repeater {
        model: cards.shownIds.length > 0 ? cards.shownIds.split(",") : []
        delegate: Card {
            id: card
            // The device's ID.
            required property string modelData
            readonly property var device: cards.logic.device(modelData) || ({})
            readonly property string deviceId: modelData
            readonly property string deviceName: device.name || ""
            readonly property string role: device.role || ""
            readonly property bool online: Boolean(device.online)
            readonly property var toggles: {
                void cards.logic.revision
                return AppController.deviceToggles(deviceId) || []
            }
            readonly property var perms: cards.logic.permissionsOf(deviceId)
            // The rows that apply, by their index in `rows`: only which
            // switches the device has counts, never whether they're on (but for
            // a `whileOn` row).
            readonly property string rowsHere: cards.rows.map((r, i) => cards.logic.applies(r, card.role)
                && card.toggles.some(t => t.name === r.toggle && (r.whileOn !== true || Boolean(t.on))) ? String(i) : "").filter(i => i.length > 0).join(",")
            readonly property bool hasExtra: cards.extra !== null && cards.extraKinds.indexOf(role) >= 0
            visible: rowsHere.length > 0 || hasExtra
            width: parent.width

            Accessible.role: Accessible.Grouping
            Accessible.name: deviceName

            Column {
                width: parent.width
                spacing: 4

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

                Repeater {
                    model: card.rowsHere.length > 0 ? card.rowsHere.split(",") : []
                    delegate: Column {
                        id: entry
                        // The row's index in `rows`, as text.
                        required property string modelData
                        readonly property var row: cards.rows[Number(modelData)] || ({})
                        readonly property var item: card.toggles.find(t => t.name === row.toggle)
                        readonly property bool on: item !== undefined && Boolean(item.on)
                        readonly property var block: cards.logic.rowBlocker(row, card.deviceId, card.deviceName, card.role)
                        readonly property bool blocked: block !== null && block.blocked
                        readonly property bool unsupported: block !== null && block.kind === "unsupported"
                        readonly property bool asked: block !== null && block.ask.length > 0
                            && cards.logic.wasAsked(card.deviceId, block.ask)
                        // Set up here, whether the phone is connected or not.
                        readonly property bool here: block !== null && block.ask === "bluetooth"
                        readonly property bool canAsk: here || (block !== null && block.ask.length > 0
                            && card.online && Boolean(card.perms.canAsk) && !asked)
                        readonly property string reason: {
                            if (!block) return ""
                            if (asked) return qsTr("Sent. Finish on %1.").arg(card.deviceName)
                            if (!here && block.ask.length > 0 && card.online && !card.perms.canAsk)
                                return block.text + " · " + qsTr("Open NectarLink on %1 to allow it.").arg(card.deviceName)
                            return block.text
                        }
                        width: parent.width

                        Divider { width: parent.width }
                        ListRow {
                            id: entryRow
                            objectName: "row:" + entry.row.toggle
                            width: parent.width
                            iconPath: entry.row.icon || ""
                            title: entry.row.title
                            description: entry.row.description || ""
                            newKey: entry.row.newKey || ""
                            dimmed: entry.blocked
                            reason: entry.reason
                            reasonMuted: entry.block !== null && (entry.block.kind === "partial" || entry.unsupported)
                            action: entry.canAsk ? entry.block.askText : ""
                            actionName: "ask:" + entry.row.toggle
                            onActionClicked: cards.logic.ask(card.deviceId, entry.block.ask)
                            Row {
                                spacing: 8
                                // The phone's storage in File Explorer, once it's on.
                                Button {
                                    visible: entry.row.toggle === "storage" && entry.on && !entry.blocked
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    iconPath: Icons.folder
                                    text: qsTr("Open")
                                    onClicked: AppController.openPhoneStorage(card.deviceId)
                                }
                                Toggle {
                                    id: entryToggle
                                    objectName: "toggle:" + entry.row.toggle
                                    // On an iPhone there's nothing to switch.
                                    visible: !entry.unsupported || (entry.on && !entry.block.iphone)
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: entry.row.title
                                    Accessible.description: entry.reason
                                    // Still turns off while blocked.
                                    enabled: !entry.blocked || entry.on
                                    // On but held back: it isn't working, so it doesn't look it.
                                    opacity: entry.blocked ? 0.38 : 1
                                    checked: entry.on
                                    onToggled: (on) => AppController.setDeviceToggle(card.deviceId, entry.row.toggle, on)
                                    Connections {
                                        target: AppController
                                        function onDeviceToggleFailed(device, name, reason) {
                                            if (device === card.deviceId && name === entry.row.toggle)
                                                entryToggle.reject(reason)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                Loader {
                    readonly property string deviceId: card.deviceId
                    readonly property string deviceName: card.deviceName
                    readonly property string role: card.role
                    readonly property bool online: card.online
                    width: parent.width
                    active: card.hasExtra
                    sourceComponent: cards.extra
                }
            }
        }
    }

    // What the feature uses, once nothing is missing. The same footer as the
    // other "is in" lines, so its link sits level with the words (#1182).
    RelatedLink {
        objectName: "usesLine"
        visible: cards.uses.length > 0 && cards.shown.some(d => d.role !== "pc") && !cards.anyMissing
        width: parent.width
        text: cards.uses.length === 0 ? ""
            : cards.uses.length === 1
            ? qsTr("Uses %1 on your phones.").arg(cards.logic.permissionName(cards.uses[0]))
            : qsTr("Uses %1 and %2 on your phones.")
                .arg(cards.uses.slice(0, -1).map(u => cards.logic.permissionName(u)).join(", "))
                .arg(cards.logic.permissionName(cards.uses[cards.uses.length - 1]))
        linkText: qsTr("Permissions")
        onActivated: cards.openPermissions()
    }
}
