// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Makes a trigger-action rule: when something happens on a phone, this PC does
// something. The last row of the rules in Settings, Shortcuts and rules; it
// opens in place.
Column {
    id: editor
    // The Settings page, for its words for triggers and actions.
    required property Item settingsPage
    // The paired devices as SettingsLogic lists them.
    property var devices: []

    property bool open: false
    property string trigger: "phone_disconnected"
    property string action: "lock_pc"
    property string tile: ""
    property string adbCommand: ""
    property string phone: ""

    readonly property var triggers: ["phone_connected", "phone_disconnected", "phone_moved_away",
        "phone_came_back", "call_ringing", "call_ended", "battery_low", "charging_started"]
    // Pausing what plays isn't there on macOS yet.
    // adb commands only while they're on (#1733).
    readonly property var actions: ["lock_pc", "pause_pc_media", "mute_pc", "unmute_pc", "run_command", "deck_tile", "adb_command"]
        .filter((a) => (a !== "pause_pc_media" || !settingsPage.onMac) && (a !== "adb_command" || AdbCommands.enabled))
    readonly property var tiles: {
        let pages = []
        try { pages = JSON.parse(DeckController.pagesJson || "[]") } catch (e) {}
        const out = []
        pages.forEach((p) => (p.tiles || []).forEach((t) => out.push({
            value: t.id, label: t.label || t.id, runs: t.kind !== "touchpad"
        })))
        return out
    }
    // The touchpad opens on the phone: a rule has nothing to run (#1704).
    readonly property var runnableTiles: tiles.filter((t) => t.runs)
    readonly property string argument: action === "run_command" ? command.text.trim()
        : action === "deck_tile" ? tile : action === "adb_command" ? adbCommand : ""
    readonly property bool complete: argument.length > 0 || !["run_command", "deck_tile", "adb_command"].includes(action)
    // The commands saved on the adb page.
    readonly property var adbCommands: {
        try { return JSON.parse(AdbCommands.saved || "[]").map((c) => ({ value: c.id, label: c.name })) } catch (e) { return [] }
    }

    // What a rule's Deck tile is called; its ID when it's gone from the Deck.
    function tileName(id) {
        const found = tiles.find((t) => t.value === id)
        return found ? found.label : id
    }

    // Why a rule doesn't run for an iPhone, or "" when it does: for the rule's
    // own phone, or any phone while an iPhone is one of them.
    function sleepNote(trigger, phone) {
        if (trigger !== "phone_connected" && trigger !== "phone_disconnected")
            return ""
        const iphones = devices.filter((d) => d.os === Iphone.os)
        const concerned = phone.length > 0 ? iphones.some((d) => d.id === phone) : iphones.length > 0
        return concerned ? qsTr("An iPhone disconnects whenever NectarLink isn't open on it, so this rule doesn't run for it.") : ""
    }

    // What a rule's adb command is called; it does nothing once it's removed there.
    function adbCommandName(id) {
        const found = adbCommands.find((c) => c.value === id)
        return found ? found.label : qsTr("This saved command is gone, so the rule does nothing.")
    }

    function start() {
        trigger = "phone_disconnected"
        action = "lock_pc"
        tile = ""
        adbCommand = ""
        phone = ""
        command.text = ""
        open = true
    }

    function save() {
        if (!complete)
            return
        const rule = { trigger: trigger, actionKind: action, actionArg: argument }
        if (phone.length > 0)
            rule.device = phone
        Preferences.saveAutomationRule(JSON.stringify(rule))
        open = false
    }

    Glides {}
    Divider { width: parent.width }

    ListRow {
        width: parent.width
        iconPath: Icons.plus
        title: qsTr("Your own rule")
        description: qsTr("Choose what happens on the phone, and what this PC does then.")
        Button {
            objectName: "automationRuleNew"
            variant: "tonal"
            size: "sm"
            visible: !editor.open
            text: qsTr("New rule")
            onClicked: editor.start()
        }
    }

    ListRow {
        width: parent.width
        visible: editor.open
        stackBelow: true
        title: qsTr("When")
        Segmented {
            objectName: "automationRuleWhen"
            options: editor.triggers.map((t) => ({ value: t, label: editor.settingsPage.formatTrigger(t) }))
            value: editor.trigger
            onPicked: (value) => editor.trigger = value
        }
    }

    AutomationRulePhone {
        width: parent.width
        visible: editor.open && shown
        stackBelow: true
        rule: ({ device: editor.phone })
        devices: editor.devices
        onPicked: (device) => editor.phone = device
    }
    // It leaves whenever its app isn't open, so "disconnects" says nothing about it.
    Txt {
        objectName: "automationRuleAsleep"
        width: parent.width
        visible: editor.open && text.length > 0
        role: "bodySmall"
        muted: true
        wrapMode: Text.WordWrap
        text: editor.sleepNote(editor.trigger, editor.phone)
    }

    ListRow {
        width: parent.width
        visible: editor.open
        stackBelow: true
        title: qsTr("Do")
        Segmented {
            objectName: "automationRuleDo"
            options: editor.actions.map((a) => ({ value: a, label: editor.settingsPage.formatAction(a) }))
            value: editor.action
            onPicked: (value) => editor.action = value
        }
    }

    ListRow {
        id: commandRow
        width: parent.width
        visible: editor.open && editor.action === "run_command"
        stackBelow: true
        title: qsTr("Command")
        description: qsTr("Runs as you, without asking, each time this happens.")
        Rectangle {
            width: Math.min(480, commandRow.fullRoom)
            height: 40
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHighest
            border.width: command.activeFocus ? 2 : 1
            border.color: command.activeFocus ? Theme.primary : Theme.outlineVariant

            Field {
                id: command
                objectName: "automationRuleCommand"
                anchors.fill: parent
                anchors.margins: 10
                Accessible.name: qsTr("Command")
                onAccepted: editor.save()
            }
        }
    }

    ListRow {
        width: parent.width
        visible: editor.open && editor.action === "deck_tile"
        stackBelow: true
        title: qsTr("Deck tile")
        description: editor.runnableTiles.length === 0 ? qsTr("The Deck has no tiles yet. Add one on the Deck page first.") : ""
        Segmented {
            objectName: "automationRuleTile"
            visible: editor.runnableTiles.length > 0
            options: editor.runnableTiles
            value: editor.tile
            onPicked: (value) => editor.tile = value
        }
    }

    ListRow {
        width: parent.width
        visible: editor.open && editor.action === "adb_command"
        stackBelow: true
        title: qsTr("adb command")
        description: editor.adbCommands.length === 0 ? qsTr("No command is saved yet. Save one on the adb page first.")
            : qsTr("Runs on the phone this happens on, without asking, if adb reaches it then.")
        Segmented {
            objectName: "automationRuleAdbCommand"
            visible: editor.adbCommands.length > 0
            options: editor.adbCommands
            value: editor.adbCommand
            onPicked: (value) => editor.adbCommand = value
        }
    }

    ListRow {
        width: parent.width
        visible: editor.open
        Row {
            spacing: 8
            Button {
                objectName: "automationRuleCancel"
                variant: "text"
                size: "sm"
                text: qsTr("Cancel")
                onClicked: editor.open = false
            }
            Button {
                objectName: "automationRuleAdd"
                size: "sm"
                enabled: editor.complete
                text: qsTr("Add rule")
                onClicked: editor.save()
            }
        }
    }
}
