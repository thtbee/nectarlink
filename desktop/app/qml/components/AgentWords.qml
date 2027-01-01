// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// The gateway's words about an agent's request, in the user's language: what
// it asks for, and the labels of the confirmation's lines.
QtObject {
    // Only actions that can ask the user are here; anything else shows the
    // title it came with.
    function titleFor(action, fallback) {
        switch (action) {
        case "notification.dismiss": return qsTranslate("AgentConfirmSheet", "Dismiss a notification")
        case "notification.action": return qsTranslate("AgentConfirmSheet", "Press a notification button")
        case "notification.reply": return qsTranslate("AgentConfirmSheet", "Reply to a notification")
        case "sms.send": return qsTranslate("AgentConfirmSheet", "Send a text message")
        case "chat.reply": return qsTranslate("AgentConfirmSheet", "Reply in a chat")
        case "call.dial": return qsTranslate("AgentConfirmSheet", "Place a call")
        case "call.control": return qsTranslate("AgentConfirmSheet", "Control the current call")
        case "clipboard.history_delete": return qsTranslate("AgentConfirmSheet", "Delete a clipboard entry")
        case "files.send": return qsTranslate("AgentConfirmSheet", "Send files to a device")
        case "link.open": return qsTranslate("AgentConfirmSheet", "Open a link on a device")
        case "pc.lock": return qsTranslate("AgentConfirmSheet", "Lock this PC")
        case "pc.power": return qsTranslate("AgentConfirmSheet", "Lock, sleep or shut down a PC")
        case "pc.wake": return qsTranslate("AgentConfirmSheet", "Wake a PC")
        case "phone.settings_set": return qsTranslate("AgentConfirmSheet", "Change a phone quick setting")
        case "photos.save": return qsTranslate("AgentConfirmSheet", "Copy photos to this PC")
        case "photos.delete": return qsTranslate("AgentConfirmSheet", "Delete photos")
        case "storage.save": return qsTranslate("AgentConfirmSheet", "Copy a phone file to this PC")
        case "storage.upload": return qsTranslate("AgentConfirmSheet", "Put a file on the phone")
        case "storage.mkdir": return qsTranslate("AgentConfirmSheet", "Make a folder on the phone")
        case "storage.rename": return qsTranslate("AgentConfirmSheet", "Rename or move a phone file")
        case "storage.delete": return qsTranslate("AgentConfirmSheet", "Delete a phone file")
        case "mirror.open": return qsTranslate("AgentConfirmSheet", "Open a phone app on this PC")
        case "app.uninstall": return qsTranslate("AgentConfirmSheet", "Uninstall a phone app")
        case "deck.run": return qsTranslate("AgentConfirmSheet", "Press a Deck tile")
        case "phone.type": return qsTranslate("AgentConfirmSheet", "Type on the phone")
        case "island.status": return qsTranslate("AgentConfirmSheet", "Show a status in Nectar Island")
        case "transfer.accept": return qsTranslate("AgentConfirmSheet", "Accept incoming files")
        default: return fallback
        }
    }

    // The labels come from `nectarlink-actions` (ask.rs). A Deck tile's lines
    // arrive translated.
    function labelFor(label) {
        switch (label) {
        case "to": return qsTr("To")
        case "to group": return qsTr("To the group")
        case "from": return qsTr("From")
        case "app": return qsTr("App")
        case "message": return qsTr("Message")
        case "notification": return qsTr("Notification")
        case "button": return qsTr("Button")
        case "call": return qsTr("Call")
        case "does": return qsTr("What it does")
        case "opens": return qsTr("Opens")
        case "replaces": return qsTr("Replaces")
        case "address": return qsTr("Address")
        case "file": return qsTr("File")
        case "files": return qsTr("Files")
        case "folder": return qsTr("Folder")
        case "names": return qsTr("Names")
        case "path": return qsTr("File or folder")
        case "paths": return qsTr("Files and folders")
        case "photos": return qsTr("Photos")
        case "picture": return qsTr("Picture")
        case "text": return qsTr("Text")
        case "setting": return qsTr("Setting")
        case "value": return qsTr("Set to")
        case "sim": return qsTr("SIM")
        case "digit": return qsTr("Key")
        default: return label
        }
    }

    // The values that are the gateway's own words, not someone's text.
    function valueFor(label, value) {
        if (label === "opens" && value === "The phone's whole screen")
            return qsTr("The phone's whole screen")
        if (label === "opens" && value === "When the device is connected again")
            return qsTr("When the device is connected again")
        if (label === "files" && value === "Everything in this folder")
            return qsTr("Everything in this folder")
        if (label === "from" && value === "An unknown device nearby")
            return qsTr("An unknown device nearby")
        if (label === "replaces" && value === "The file with that name, for good")
            return qsTr("The file with that name, for good")
        if (label === "value" && value === "on")
            return qsTr("On")
        if (label === "value" && value === "off")
            return qsTr("Off")
        if (label === "does") {
            switch (value) {
            case "lock": return qsTr("Locks it")
            case "sleep": return qsTr("Puts it to sleep")
            case "hibernate": return qsTr("Hibernates it")
            case "shutdown": return qsTr("Shuts it down")
            case "trash": return qsTr("Moves them to the phone's trash")
            }
        }
        return value
    }
}
