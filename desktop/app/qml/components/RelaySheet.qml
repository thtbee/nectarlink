// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma ComponentBehavior: Bound
import QtQuick
import app.nectarlink

Sheet {
    id: sheet
    cardWidth: 540

    property string snapshotJson: "null"
    readonly property var snapshot: JSON.parse(snapshotJson)
    readonly property var probes: JSON.parse(Diagnostics.relayProbes || "[]")
    property string editError: ""
    readonly property var regions: [
        { key: "north_america_east", title: qsTr("North America · East") },
        { key: "north_america_west", title: qsTr("North America · West") },
        { key: "europe", title: qsTr("Europe") },
        { key: "asia_pacific", title: qsTr("Asia-Pacific") },
        { key: "custom", title: qsTr("Custom") }
    ]

    function edit(url, action) {
        const result = Diagnostics.editRelay(url, action)
        switch (result) {
        case "":
            editError = ""
            snapshotJson = Diagnostics.relaySnapshot()
            return true
        case "invalid":
            editError = qsTr("Enter just the address, for example https://relay.example.com")
            break
        case "duplicate":
            editError = qsTr("This relay is already in the list.")
            break
        case "limit":
            editError = qsTr("The list can hold up to 16 custom relays.")
            break
        case "unavailable":
            editError = qsTr("The connection isn't running. Restart NectarLink.")
            break
        default:
            editError = qsTr("Couldn't save the relay settings.")
        }
        return false
    }

    function addRelay() {
        if (address.text.trim().length > 0 && edit(address.text, "add"))
            address.clear()
    }

    onOpenedChanged: {
        if (opened) {
            snapshotJson = Diagnostics.relaySnapshot()
            editError = ""
        }
    }

    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized

    Timer {
        interval: 2000
        repeat: true
        running: sheet.opened && sheet.visible && sheet.windowShown
        onRunningChanged: if (running) sheet.snapshotJson = Diagnostics.relaySnapshot()
        onTriggered: sheet.snapshotJson = Diagnostics.relaySnapshot()
    }

    Column {
        width: parent.width
        spacing: 10

        Glides {}
        Row {
            width: parent.width
            spacing: 8
            Txt {
                width: parent.width - closeButton.width - parent.spacing
                anchors.verticalCenter: parent.verticalCenter
                role: "headline"
                text: qsTr("Relay servers")
            }
            Button {
                id: closeButton
                variant: "text"
                text: qsTr("Close")
                onClicked: sheet.close()
            }
        }
        Txt {
            width: parent.width
            wrapMode: Text.Wrap
            muted: true
            visible: sheet.snapshot === null || !Preferences.awayMode
            text: sheet.snapshot === null ? qsTr("Waiting for the connection…")
                                          : qsTr("Turn on Connect over mobile data to use relays.")
        }
        Txt {
            width: parent.width
            wrapMode: Text.Wrap
            muted: true
            text: qsTr("When your devices can't reach each other directly, a relay passes their traffic on, still encrypted. Choose which ones this PC may use.")
        }
        Txt { role: "label"; text: qsTr("In use now") }
        Txt {
            visible: !sheet.snapshot || sheet.snapshot.home.length === 0
            text: qsTr("No relay in use")
            muted: true
        }
        Repeater {
            model: SyncModel { rows: sheet.snapshot ? sheet.snapshot.home.map(r => Object.assign({ id: r.url }, r)) : [] }
            delegate: Txt {
                required property string json
                readonly property var modelData: JSON.parse(json)
                width: parent.width
                wrapMode: Text.Wrap
                text: modelData.connected ? qsTr("Connected · %1").arg(modelData.url)
                      : modelData.failed ? qsTr("Connection failed · %1").arg(modelData.url)
                                         : qsTr("Connecting · %1").arg(modelData.url)
            }
        }
        Txt { role: "label"; text: qsTr("Devices using a relay") }
        Txt {
            visible: !sheet.snapshot || sheet.snapshot.routes.length === 0
            text: qsTr("None")
            muted: true
        }
        Repeater {
            model: SyncModel { rows: sheet.snapshot ? sheet.snapshot.routes.map(r => Object.assign({ id: r.device + " " + r.url }, r)) : [] }
            delegate: Txt {
                required property string json
                readonly property var modelData: JSON.parse(json)
                width: parent.width
                wrapMode: Text.Wrap
                text: qsTr("%1 via %2").arg(modelData.device).arg(modelData.url)
            }
        }
        Divider { width: parent.width }

        Button {
            variant: "tonal"
            text: Diagnostics.relayCheckBusy ? qsTr("Checking relays…") : qsTr("Check all relays")
            enabled: sheet.snapshot !== null && !Diagnostics.relayCheckBusy
            onClicked: Diagnostics.checkRelays()
        }
        Txt { role: "label"; text: qsTr("Custom relay address") }
        Row {
            width: parent.width
            spacing: 8
            Rectangle {
                width: parent.width - addButton.width - parent.spacing
                height: 40
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHighest
                border.width: address.activeFocus ? 2 : 1
                border.color: address.activeFocus ? Theme.primary : Theme.outlineVariant
                Txt {
                    anchors.fill: parent
                    anchors.margins: 10
                    text: "https://relay.example.com"
                    muted: true
                    visible: Theme.hintShown(address)
                }
                Field {
                    id: address
                    anchors.fill: parent
                    anchors.margins: 10
                    maximumLength: 1024
                    Accessible.name: qsTr("Custom relay address")
                    onAccepted: sheet.addRelay()
                }
            }
            Button {
                id: addButton
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Add relay")
                enabled: sheet.snapshot !== null && address.text.trim().length > 0
                onClicked: sheet.addRelay()
            }
        }
        Txt {
            width: parent.width
            wrapMode: Text.Wrap
            visible: text.length > 0
            text: sheet.editError
        }

        Repeater {
            model: sheet.regions
            delegate: Column {
                id: group
                required property var modelData
                readonly property var servers: sheet.snapshot
                    ? sheet.snapshot.servers.filter(server => server.region === modelData.key) : []
                // The rows, by address: a string, so the 2 s refresh and a
                // switch turned on or off don't make the rows (and the
                // switches) again.
                readonly property string urls: servers.map(server => server.url).join(" ")
                width: parent.width
                spacing: 6
                visible: servers.length > 0
                Glides {}
                Divider { width: parent.width }
                Txt { role: "label"; text: group.modelData.title }
                Repeater {
                    model: SyncModel { rows: group.urls.split(" ") }
                    delegate: Row {
                        id: serverRow
                        // The relay's address.
                        required property string rid
                        readonly property var server: group.servers.find(s => s.url === rid) || ({ url: rid })
                        readonly property var probe: sheet.probes.find(result => result.url === rid)
                        width: group.width
                        spacing: 8
                        Column {
                            width: serverRow.width - controls.width - serverRow.spacing
                            Txt {
                                width: parent.width
                                wrapMode: Text.Wrap
                                text: serverRow.server.provider
                                    ? qsTr("%1 · %2").arg(serverRow.server.provider).arg(serverRow.server.url)
                                    : serverRow.server.url
                            }
                            Row {
                                anchors.left: parent.left
                                spacing: 5
                                StatusDot {
                                    anchors.verticalCenter: parent.verticalCenter
                                    online: !Diagnostics.relayCheckBusy
                                        && !!serverRow.probe && serverRow.probe.rtt_ms !== null
                                }
                                Txt {
                                    muted: true
                                    role: "bodySmall"
                                    text: Diagnostics.relayCheckBusy ? qsTr("Checking…")
                                          : !serverRow.probe ? qsTr("Not checked")
                                          : serverRow.probe.rtt_ms !== null ? qsTr("%1 ms").arg(serverRow.probe.rtt_ms)
                                          : serverRow.probe.timed_out ? qsTr("Timed out") : qsTr("Unreachable")
                                }
                            }
                        }
                        Row {
                            id: controls
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 6
                            Button {
                                visible: group.modelData.key === "custom"
                                variant: "text"
                                size: "sm"
                                text: qsTr("Remove")
                                onClicked: sheet.edit(serverRow.server.url, "remove")
                            }
                            Toggle {
                                id: relaySwitch
                                anchors.verticalCenter: parent.verticalCenter
                                label: qsTr("Use %1").arg(serverRow.server.url)
                                checked: Boolean(serverRow.server.enabled)
                                onToggled: function(enabled) {
                                    if (!sheet.edit(serverRow.server.url, enabled ? "enable" : "disable"))
                                        relaySwitch.reject(sheet.editError)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
