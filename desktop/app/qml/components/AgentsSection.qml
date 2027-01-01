// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings > AI agents: the switch, the agents with their permissions, how
// to connect each one, and what they did.
Column {
    id: section
    spacing: Theme.gutter

    readonly property var clients: { try { return JSON.parse(Agents.clients) } catch (e) { return [] } }
    // Those that may do something now. The local automation API is one of them, with its own switch
    // under Connection.
    readonly property var shownClients: clients.filter(c => c.api ? Preferences.localApiEnabled : Preferences.agentAccessEnabled)
    readonly property bool inUse: Preferences.agentAccessEnabled || Preferences.localApiEnabled
    readonly property var sendFolders: { try { return JSON.parse(Agents.sendFolders) } catch (e) { return [] } }
    // The user wants to pick a folder agents may send from.
    signal sendFolderRequested()
    // The programs that asked to show a status in Nectar Island, and what the user said.
    readonly property var islandPrograms: { try { return JSON.parse(Agents.islandPrograms) } catch (e) { return [] } }
    readonly property var activity: { try { return JSON.parse(Agents.activity) } catch (e) { return [] } }
    // The same with an ID for each, so a new one comes in above the others:
    // when, who and what, counted from the oldest where that's the same.
    readonly property var activityRows: {
        const seen = {}
        return activity.slice().reverse().map(a => {
            const key = a.ts + "|" + a.client + "|" + a.action
            seen[key] = (seen[key] || 0) + 1
            return Object.assign({ id: key + "|" + seen[key] }, a)
        }).reverse()
    }
    // What an agent may be allowed, area by area. `write: false` areas can only be read.
    readonly property var scopes: [
        { id: "devices", label: qsTr("Devices"), write: true },
        { id: "notifications", label: qsTr("Notifications"), write: true },
        { id: "notifications.sensitive", label: qsTr("One-time codes and private notifications"), write: false },
        { id: "messages", label: qsTr("Messages"), write: true },
        { id: "calls", label: qsTr("Calls"), write: true },
        { id: "contacts", label: qsTr("Contacts"), write: false },
        { id: "clipboard", label: qsTr("Clipboard"), write: true },
        { id: "files", label: qsTr("Files and Timeline"), write: true },
        { id: "media", label: qsTr("Media"), write: true },
        { id: "photos", label: qsTr("Photos"), write: true },
        { id: "storage", label: qsTr("Phone storage"), write: true },
        { id: "phone_settings", label: qsTr("Phone quick settings"), write: true },
        { id: "mirroring", label: qsTr("Phone app windows"), write: true },
        { id: "deck", label: qsTr("Deck"), write: true },
        { id: "pc_actions", label: qsTr("Lock, sleep, shut down and wake PCs"), write: true }
    ]
    property string newPreset: "read_only"
    property string addError: ""
    // The agent being connected: its label and its name.
    property string shownLabel: ""
    property string shownName: ""
    // How to set it up by hand: "mcp", "cli" or "http"; "" while that's closed.
    property string byHand: ""
    // The agent whose permissions are open.
    property string editing: ""
    // Whose activity is listed ("" for everyone's), and how much of it.
    property string activityOf: ""
    property int activityShown: 30
    readonly property bool onScreen: visible && !!Window.window && Window.window.visible
    onOnScreenChanged: Agents.showPage(onScreen)
    Component.onCompleted: Agents.showPage(onScreen)
    Component.onDestruction: Agents.showPage(false)
    onActivityOfChanged: {
        activityShown = 30
        Agents.showActivity(activityOf, activityShown)
    }
    onActivityShownChanged: Agents.showActivity(activityOf, activityShown)
    // When the agent being connected last reached NectarLink, as the card opened.
    property real shownSince: 0
    // Whether it has reached NectarLink since.
    readonly property bool shownConnected: clients.some(c => c.label === shownLabel && c.lastUsed > shownSince)

    function accessOf(grants, scope) {
        if (grants.indexOf(scope + ":write") >= 0) return "write"
        if (grants.indexOf(scope + ":read") >= 0) return "read"
        return "off"
    }
    function showConnect(label, name) {
        const known = clients.find(c => c.label === label)
        shownSince = known ? known.lastUsed : 0
        shownLabel = label
        shownName = name
        byHand = ""
        Qt.callLater(revealConnect)
    }
    // Scrolls the page up to the connect card, which sits above the list of
    // agents (Connect is usually pressed with the card out of view).
    function revealConnect() {
        let flick = section.parent
        while (flick && !(flick.contentItem && flick.contentY !== undefined))
            flick = flick.parent
        if (!flick || !connectCard.visible)
            return
        const y = connectCard.mapToItem(flick.contentItem, 0, 0).y - Theme.gutter
        flick.contentY = Math.max(0, Math.min(y, flick.contentHeight - flick.height))
    }
    // A name as an agent's label: lowercase letters, digits and hyphens.
    function slug(name) {
        const s = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40)
        return s.length > 0 ? s : "agent"
    }
    function freeLabel(name) {
        const base = slug(name)
        let label = base, n = 2
        const taken = (l) => clients.some(c => c.label === l)
        while (taken(label)) label = base + "-" + (n++)
        return label
    }
    function presetName(p) {
        return p === "everyday" ? qsTr("Everyday") : p === "read_only" ? qsTr("Read only") : qsTr("Custom")
    }
    function decisionName(d) {
        switch (d) {
        case "ok": return qsTr("done")
        case "confirm_denied": return qsTr("denied by you")
        case "confirm_timeout": return qsTr("not approved in time")
        case "confirm_pending": return qsTr("waiting for you")
        case "confirm_late": return qsTr("allowed later")
        case "scope_denied": return qsTr("not permitted")
        case "read_only": return qsTr("blocked, read-only")
        case "toggle_denied": return qsTr("off for that device")
        case "rate_limited": return qsTr("too many requests")
        case "refused": return qsTr("refused")
        case "timeout": return qsTr("stopped, took too long")
        case "device_denied": return qsTr("not for that device")
        default: return qsTr("failed")
        }
    }

    Glides {}
    Card {
        width: parent.width
        Column {
            width: parent.width
            Glides {}
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.terminal
                title: qsTr("Let AI agents use NectarLink")
                description: Preferences.agentAccessEnabled
                    ? qsTr("Each agent gets only the permissions you give it. Sensitive actions always ask you first.")
                    : qsTr("AI assistants on this PC can read and act through NectarLink, with your approval.")
                Toggle {
                    label: qsTr("Let AI agents use NectarLink")
                    checked: Preferences.agentAccessEnabled
                    onToggled: (on) => Preferences.agentAccessEnabled = on
                }
            }
            Divider { width: parent.width; visible: Preferences.agentAccessEnabled }
            ListRow {
                width: parent.width
                visible: Preferences.agentAccessEnabled
                iconPath: StrokeIcons.lock
                title: qsTr("Read-only for every agent")
                description: qsTr("Agents can look, but can't send, change or delete anything.")
                Toggle {
                    label: qsTr("Read-only for every agent")
                    checked: Preferences.agentReadOnly
                    onToggled: (on) => Preferences.agentReadOnly = on
                }
            }
        }
    }

    Card {
        width: parent.width
        visible: Preferences.agentAccessEnabled
        Column {
            width: parent.width
            spacing: 12
            Txt { text: qsTr("Add an agent"); role: "title" }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Name it, choose what it may do, then paste one prompt into it.")
            }
            Rectangle {
                width: Math.min(parent.width, 360)
                height: 40
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHighest
                border.width: agentName.activeFocus ? 2 : 1
                border.color: agentName.activeFocus ? Theme.primary : Theme.outlineVariant
                Txt {
                    anchors.fill: parent
                    anchors.margins: 10
                    text: qsTr("My agent")
                    muted: true
                    visible: Theme.hintShown(agentName)
                }
                Field {
                    id: agentName
                    anchors.fill: parent
                    anchors.margins: 10
                    maximumLength: 60
                    Accessible.name: qsTr("Agent name")
                    onAccepted: createButton.clicked()
                }
            }
            Segmented {
                options: [
                    { value: "read_only", label: qsTr("Read only") },
                    { value: "everyday", label: qsTr("Everyday") }
                ]
                value: section.newPreset
                onPicked: (value) => section.newPreset = value
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: section.newPreset === "everyday"
                      ? qsTr("Reads everything except the clipboard and one-time codes. Can send messages, files and notifications, control media, copy photos, open phone apps on this PC and change quick settings. Always asks before it texts, replies, calls or deletes.")
                      : qsTr("Reads devices, notifications, messages, calls, contacts, photos, files and media. Can't change anything. The clipboard and one-time codes stay private.")
            }
            Row {
                spacing: 10
                Button {
                    id: createButton
                    text: qsTr("Create")
                    onClicked: {
                        const name = agentName.text.trim().length > 0 ? agentName.text.trim() : qsTr("My agent")
                        const label = section.freeLabel(name)
                        section.addError = Agents.addAgent(label, name, "mcp-stdio", section.newPreset)
                        if (section.addError.length === 0) {
                            agentName.text = ""
                            section.showConnect(label, name)
                        }
                    }
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: section.addError.length > 0
                    text: section.addError
                    color: Theme.error
                }
            }
        }
    }

    Card {
        id: connectCard
        width: parent.width
        visible: Preferences.agentAccessEnabled && section.shownLabel.length > 0
        Column {
            width: parent.width
            spacing: 10
            Glides {}
            Txt {
                width: parent.width
                role: "title"
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
                text: qsTr("Connect %1").arg(section.shownName)
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Paste this into your agent. It sets itself up.")
            }
            Rectangle {
                width: parent.width
                height: Math.min(promptText.implicitHeight + 20, 200)
                radius: Theme.radiusSm
                color: Theme.surfaceContainerHigh
                Flickable {
                    id: promptFlick
                    anchors.fill: parent
                    anchors.margins: 10
                    contentHeight: promptText.implicitHeight
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    interactive: contentHeight > height
                    Txt {
                        id: promptText
                        width: promptFlick.width
                        role: "code"
                        wrapMode: Text.WordWrap
                        textFormat: Text.PlainText
                        text: section.shownLabel.length > 0 ? Agents.prompt(section.shownLabel) : ""
                    }
                }
                ScrollRail { flick: promptFlick; inset: 2 }
            }
            Row {
                spacing: 12
                Button {
                    text: qsTr("Copy prompt")
                    iconPath: Icons.copy
                    onClicked: AppController.copyText(promptText.text)
                }
                Row {
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6
                    StatusDot {
                        anchors.verticalCenter: parent.verticalCenter
                        online: section.shownConnected
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        muted: !section.shownConnected
                        text: section.shownConnected ? qsTr("Connected") : qsTr("Waiting for the agent…")
                    }
                }
            }
            Button {
                variant: "text"
                size: "sm"
                iconPath: section.byHand.length > 0 ? Icons.chevronUp : Icons.chevronDown
                text: qsTr("Set up by hand")
                onClicked: section.byHand = section.byHand.length > 0 ? "" : "mcp"
            }
            Column {
                width: parent.width
                spacing: 8
                visible: section.byHand.length > 0
                Segmented {
                    options: [
                        { value: "mcp", label: qsTr("MCP") },
                        { value: "cli", label: qsTr("Command line") },
                        { value: "http", label: qsTr("HTTP") }
                    ]
                    value: section.byHand
                    onPicked: (value) => section.byHand = value
                }
                Txt {
                    width: parent.width
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                    text: section.byHand === "cli"
                          ? qsTr("Run commands like these. The first lists everything the agent may do.")
                          : section.byHand === "http"
                          ? qsTr("For your own scripts. Read the token from that file each time; never paste it anywhere.")
                          : qsTr("Add this to the agent's MCP settings.")
                }
                Rectangle {
                    width: parent.width
                    height: snippetText.implicitHeight + 20
                    radius: Theme.radiusSm
                    color: Theme.surfaceContainerHigh
                    Txt {
                        id: snippetText
                        anchors.fill: parent
                        anchors.margins: 10
                        role: "code"
                        wrapMode: Text.WrapAnywhere
                        textFormat: Text.PlainText
                        text: section.shownLabel.length > 0 && section.byHand.length > 0
                              ? Agents.snippet(section.shownLabel, section.byHand) : ""
                    }
                }
                Button {
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Copy")
                    onClicked: AppController.copyText(snippetText.text)
                }
            }
            Button {
                variant: "text"
                size: "sm"
                text: qsTr("Done")
                onClicked: section.shownLabel = ""
            }
        }
    }

    Card {
        width: parent.width
        objectName: "agentClients"
        visible: section.shownClients.length > 0
        Column {
            width: parent.width
            Glides {}
            Txt { text: qsTr("Agents"); role: "title"; bottomPadding: 8 }
            Repeater {
                model: SyncModel { rows: section.shownClients }
                Column {
                    required property string json
                    required property int index
                    readonly property var modelData: JSON.parse(json)
                    width: parent.width
                    Glides {}
                    Divider { width: parent.width; visible: index > 0 }
                    ListRow {
                        width: parent.width
                        iconPath: StrokeIcons.terminal
                        title: modelData.name + (modelData.paused ? " · " + qsTr("paused")
                                                 : modelData.asksPaused ? " · " + qsTr("requests that ask you are paused") : "")
                        description: (modelData.api ? qsTr("Scripts and tools on this PC") : section.presetName(modelData.preset))
                                     + (Array.isArray(modelData.devices) ? " · " + qsTr("chosen devices only") : "")
                                     + " · " + (modelData.lastUsed > 0
                                                ? qsTr("last used %1").arg(new Date(modelData.lastUsed * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat))
                                                : qsTr("not connected yet"))
                        Row {
                            spacing: 6
                            Button {
                                variant: "text"
                                size: "sm"
                                visible: !modelData.api
                                text: qsTr("Connect")
                                onClicked: section.showConnect(modelData.label, modelData.name)
                            }
                            Button {
                                variant: "text"
                                size: "sm"
                                visible: !modelData.api || (modelData.remembered || []).length > 0
                                text: qsTr("Permissions")
                                onClicked: section.editing = section.editing === modelData.id ? "" : modelData.id
                            }
                            Button {
                                variant: "text"
                                size: "sm"
                                text: modelData.paused || modelData.asksPaused ? qsTr("Resume") : qsTr("Pause")
                                onClicked: Agents.setPaused(modelData.id, !(modelData.paused || modelData.asksPaused))
                            }
                            Button {
                                variant: "tonal"
                                size: "sm"
                                visible: !modelData.api
                                text: qsTr("Remove")
                                onClicked: Agents.remove(modelData.id)
                            }
                        }
                    }
                    Column {
                        id: permissions
                        readonly property var grants: modelData.grants
                        readonly property string clientId: modelData.id
                        width: parent.width
                        visible: section.editing === modelData.id
                        spacing: 6
                        bottomPadding: 12
                        Txt {
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            wrapMode: Text.WordWrap
                            text: qsTr("A device's own permissions still apply.")
                        }
                        Repeater {
                            model: modelData.api ? [] : section.scopes
                            Item {
                                required property var modelData
                                width: permissions.width
                                height: Math.max(scopeName.implicitHeight, scopeLevel.implicitHeight)
                                Txt {
                                    id: scopeName
                                    anchors.left: parent.left
                                    anchors.right: scopeLevel.left
                                    anchors.rightMargin: 12
                                    anchors.verticalCenter: parent.verticalCenter
                                    wrapMode: Text.WordWrap
                                    text: modelData.label
                                }
                                Segmented {
                                    id: scopeLevel
                                    anchors.right: parent.right
                                    anchors.verticalCenter: parent.verticalCenter
                                    options: modelData.write
                                        ? [{ value: "off", label: qsTr("Off") }, { value: "read", label: qsTr("Read") }, { value: "write", label: qsTr("Read and act") }]
                                        : [{ value: "off", label: qsTr("Off") }, { value: "read", label: qsTr("Read") }]
                                    value: section.accessOf(permissions.grants, modelData.id)
                                    onPicked: (value) => Agents.setAccess(permissions.clientId, modelData.id, value)
                                }
                            }
                        }
                        AgentLimits {
                            width: permissions.width
                            topPadding: 6
                            clientId: permissions.clientId
                            choosesDevices: !modelData.api
                            allowed: modelData.devices
                            remembered: modelData.remembered || []
                        }
                    }
                }
            }
        }
    }

    // Which files an agent may send without a question. Empty until the user
    // chooses: every file is asked about.
    Card {
        width: parent.width
        visible: section.inUse
        Column {
            width: parent.width
            Glides {}
            ListRow {
                objectName: "agentSendFolders"
                width: parent.width
                iconPath: StrokeIcons.folder
                newKey: "agent-send-folders"
                title: qsTr("Folders agents can send files from")
                description: section.sendFolders.length > 0
                    ? qsTr("Every agent that may send files can send what's in these without asking. For any other file, NectarLink asks you first.")
                    : qsTr("None yet. NectarLink asks before an agent sends any file, except from folders you add here.")
                Button {
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Add folder")
                    onClicked: section.sendFolderRequested()
                }
            }
            Repeater {
                model: SyncModel { rows: section.sendFolders.map(f => Object.assign({ id: f.path }, f)) }
                Item {
                    required property string json
                    readonly property var modelData: JSON.parse(json)
                    width: parent.width
                    height: Math.max(folderName.implicitHeight, removeFolder.height) + 8
                    Txt {
                        id: folderName
                        anchors { left: parent.left; leftMargin: 34; right: removeFolder.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                        // The whole path: two folders can differ anywhere in it.
                        wrapMode: Text.Wrap
                        textFormat: Text.PlainText
                        text: modelData.name
                    }
                    Button {
                        id: removeFolder
                        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                        variant: "text"
                        size: "sm"
                        // "Remove" alone, next to a folder, reads as deleting the folder in some languages.
                        text: qsTranslate("SettingsPage", "Remove from list")
                        Accessible.name: text + ": " + modelData.name
                        onClicked: Agents.removeSendFolder(modelData.path)
                    }
                }
            }
        }
    }

    // The programs the user was asked about for Nectar Island, each with its switch.
    Card {
        width: parent.width
        objectName: "islandPrograms"
        visible: Preferences.localApiEnabled && section.islandPrograms.length > 0
        Column {
            width: parent.width
            spacing: 8
            Glides {}
            Txt { text: qsTr("Programs in Nectar Island"); role: "title" }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: Preferences.nectarIsland
                    ? qsTr("They can show a short status there through the local automation API.")
                    : qsTr("They can show a short status there through the local automation API. Nectar Island is off now.")
            }
            Repeater {
                model: SyncModel { rows: section.islandPrograms.map(p => Object.assign({ id: p.name }, p)) }
                Item {
                    id: programRow
                    required property string json
                    readonly property var modelData: JSON.parse(json)
                    width: parent.width
                    height: Math.max(programName.implicitHeight, removeProgram.height, programSwitch.height)
                    Txt {
                        id: programName
                        anchors { left: parent.left; right: removeProgram.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                        text: programRow.modelData.name
                    }
                    Button {
                        id: removeProgram
                        anchors { right: programSwitch.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                        variant: "text"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Remove from list")
                        Accessible.name: text + ": " + programRow.modelData.name
                        onClicked: Agents.removeIslandProgram(programRow.modelData.name)
                    }
                    Toggle {
                        id: programSwitch
                        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                        label: programRow.modelData.name
                        checked: programRow.modelData.allowed
                        onToggled: (on) => Agents.allowIslandProgram(programRow.modelData.name, on)
                    }
                }
            }
        }
    }

    Card {
        width: parent.width
        visible: section.inUse
        Column {
            width: parent.width
            spacing: 6
            Glides {}
            Row {
                width: parent.width
                Txt { text: qsTr("Activity"); role: "title"; width: parent.width - clearButton.width }
                Button {
                    id: clearButton
                    variant: "text"
                    size: "sm"
                    visible: section.activity.length > 0
                    text: qsTr("Clear")
                    onClicked: Agents.clearActivity()
                }
            }
            Segmented {
                visible: section.shownClients.length > 1
                options: [{ value: "", label: qsTr("All agents") }]
                    .concat(section.shownClients.slice(0, 4).map(c => ({ value: c.id, label: c.name })))
                value: section.activityOf
                onPicked: (value) => section.activityOf = value
            }
            Txt {
                visible: section.activity.length === 0
                muted: true
                text: qsTr("Nothing yet.")
            }
            Repeater {
                model: SyncModel { rows: section.activityRows }
                Txt {
                    required property string json
                    readonly property var modelData: JSON.parse(json)
                    width: parent.width
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    textFormat: Text.PlainText
                    text: new Date(modelData.ts * 1000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
                          + "  " + modelData.client + "  " + modelData.action
                          + (modelData.device ? " (" + modelData.device + ")" : "")
                          + "  " + section.decisionName(modelData.decision)
                }
            }
            Button {
                variant: "text"
                size: "sm"
                visible: section.activity.length >= section.activityShown && section.activityShown < 1000
                text: qsTr("Show more")
                onClicked: section.activityShown = Math.min(1000, section.activityShown + 100)
            }
        }
    }
}
