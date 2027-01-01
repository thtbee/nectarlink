// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Connection Doctor: what stands between the phone and this PC, worst
// first, each with a fix when one can be made from here.
Sheet {
    id: sheet
    cardWidth: 520

    readonly property var checks: { try { return JSON.parse(Diagnostics.doctorChecks) } catch (e) { return [] } }
    // Test the connection (#726): one row per connected device, [{ title, detail, ok }].
    readonly property var linkResults: { try { return JSON.parse(Diagnostics.linkTestResults) } catch (e) { return [] } }
    readonly property bool allWell: checks.length > 0 && checks.every(c => fine(c))
    // Checks for features that need setup (ids "linux-..."), for how this window is
    // drawn, and for a cable beside a phone that's connected, as opposed to what stands between the phone and this PC.
    readonly property bool connectionWell: checks.length > 0
        && checks.every(c => fine(c) || c.id === "graphics" || c.id === "adb-cable" || c.id.startsWith("linux-"))

    // "info" is nothing wrong: something you may not need, or turned off.
    function fine(check) { return check.outcome === "ok" || check.outcome === "info" }

    function fixLabel(fix) {
        switch (fix) {
        case "firewall": return qsTr("Allow")
        case "network-settings":
        case "firewall-settings":
        case "local-network-settings": return qsTr("Open settings")
        case "reconnect": return qsTr("Reconnect")
        case "start-adb": return qsTr("Start adb")
        case "get-adb": return qsTr("Set up USB")
        case "get-driver": return qsTranslate("PhoneInstallPane", "Find the driver")
        default: return ""
        }
    }

    Column {
        width: parent.width
        spacing: 16

        Glides {}
        Item {
            width: parent.width
            height: Math.max(heading.height, busy.height)
            Txt {
                id: heading
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Connection Doctor")
                role: "headline"
            }
            Spinner {
                id: busy
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: Diagnostics.doctorBusy
            }
        }
        Txt {
            objectName: "doctorSummary"
            width: parent.width
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: Diagnostics.doctorBusy && sheet.checks.length === 0
                  ? qsTr("Checking network and firewall…")
                  : sheet.allWell
                    ? qsTr("Everything looks right.")
                    : sheet.connectionWell
                      ? qsTr("Your phone can reach this PC. A few features need you:")
                      : qsTr("What keeps your phone from connecting:")
        }

        Flickable {
            width: parent.width
            height: Math.min(checksColumn.height, 360)
            contentWidth: width
            contentHeight: checksColumn.height
            clip: true
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: checksColumn
                width: parent.width
                spacing: 2
                opacity: Diagnostics.doctorBusy ? 0.55 : 1
                Behavior on opacity { NumberAnimation { duration: Theme.fadeNormal } }
                Glides {}
                Repeater {
                    model: SyncModel { rows: sheet.checks }
                    delegate: Rectangle {
                        id: row
                        required property string json
                        readonly property var modelData: JSON.parse(json)
                        readonly property bool hasFix: row.modelData.fix !== undefined && row.modelData.fix !== ""
                        width: parent.width
                        height: Math.max(badge.height, words.height, actionsRow.height) + 20
                        radius: Theme.radiusMd
                        color: "transparent"

                        Rectangle {
                            id: badge
                            anchors.left: parent.left
                            anchors.leftMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            width: 28; height: 28
                            radius: 14
                            color: row.modelData.outcome === "ok" ? Theme.secondaryContainer
                                 : row.modelData.outcome === "info" ? Theme.surfaceContainerHigh
                                 : row.modelData.outcome === "warn" ? Qt.alpha(Theme.warning, 0.18)
                                 : Qt.alpha(Theme.error, 0.16)
                            Icon {
                                anchors.centerIn: parent
                                size: 18
                                name: row.modelData.outcome === "ok" ? Icons.check
                                    : row.modelData.outcome === "info" ? Icons.info : Icons.warning
                                color: row.modelData.outcome === "ok" ? Theme.secondaryContainerContent
                                     : row.modelData.outcome === "info" ? Theme.surfaceContentVariant
                                     : row.modelData.outcome === "warn" ? Theme.warning : Theme.error
                            }
                        }
                        Column {
                            id: words
                            anchors.left: badge.right
                            anchors.leftMargin: 14
                            anchors.right: actionsRow.visible ? actionsRow.left : parent.right
                            anchors.rightMargin: actionsRow.visible ? 12 : 8
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 3
                            Txt { width: parent.width; text: row.modelData.title; role: "title"; size: 14; wrapMode: Text.WordWrap }
                            Txt {
                                width: parent.width
                                visible: row.modelData.detail.length > 0
                                text: row.modelData.detail
                                role: "bodySmall"
                                muted: true
                                wrapMode: Text.WordWrap
                            }
                        }
                        Row {
                            id: actionsRow
                            anchors.right: parent.right
                            anchors.rightMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 6
                            visible: row.hasFix

                            Button {
                                visible: row.modelData.fix === "firewall"
                                enabled: !Diagnostics.doctorBusy
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Firewall settings")
                                onClicked: Diagnostics.doctorFix("firewall-settings")
                            }
                            Button {
                                id: fixButton
                                // A fix this sheet has no words for gets no blank button.
                                visible: sheet.fixLabel(row.modelData.fix).length > 0
                                enabled: !Diagnostics.doctorBusy
                                variant: row.modelData.outcome === "fail" ? "fill" : "tonal"
                                size: "sm"
                                text: sheet.fixLabel(row.modelData.fix)
                                onClicked: {
                                    // Getting the USB tools is a page of its own (Settings › Install on a phone).
                                    if (row.modelData.fix === "get-adb") {
                                        sheet.close()
                                        AppController.triggerHighlight("settings:install_phone")
                                    } else if (row.modelData.fix === "get-driver") {
                                        Links.open("oemUsb")
                                    } else {
                                        Diagnostics.doctorFix(row.modelData.fix)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Divider { width: parent.width }

        Item {
            width: parent.width
            height: Math.max(testWords.height, testButton.height)
            Column {
                id: testWords
                anchors.left: parent.left
                anchors.leftMargin: 8
                anchors.right: testButton.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 3
                Txt { width: parent.width; text: qsTr("Round trip and speed"); role: "title"; size: 14; wrapMode: Text.WordWrap }
                Txt {
                    width: parent.width
                    text: Diagnostics.linkTestBusy
                          ? qsTr("Measuring. This takes a few seconds.")
                          : qsTr("Measures the connection to your phone.")
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                }
            }
            Button {
                id: testButton
                objectName: "testConnection"
                anchors.right: parent.right
                anchors.rightMargin: 6
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                text: qsTr("Test the connection")
                busy: Diagnostics.linkTestBusy
                onClicked: Diagnostics.testConnection()
            }
        }

        Column {
            width: parent.width
            spacing: 10
            visible: sheet.linkResults.length > 0
            opacity: Diagnostics.linkTestBusy ? 0.55 : 1
            Glides {}
            Repeater {
                model: SyncModel { rows: sheet.linkResults.map((r, i) => Object.assign({ id: String(i) }, r)) }
                delegate: Item {
                    id: result
                    required property string json
                    readonly property var modelData: JSON.parse(json)
                    width: parent.width
                    height: Math.max(resultIcon.height, resultWords.height)
                    Icon {
                        id: resultIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 8
                        y: 2
                        size: 16
                        name: result.modelData.ok ? Icons.check : Icons.warning
                        color: result.modelData.ok ? Theme.primary : Theme.warning
                    }
                    Column {
                        id: resultWords
                        anchors.left: resultIcon.right
                        anchors.leftMargin: 12
                        anchors.right: parent.right
                        anchors.rightMargin: 8
                        spacing: 2
                        Txt { width: parent.width; text: result.modelData.title; role: "label"; wrapMode: Text.WordWrap }
                        Txt {
                            width: parent.width
                            text: result.modelData.detail
                            role: "bodySmall"
                            muted: true
                            wrapMode: Text.WordWrap
                        }
                    }
                }
            }
        }

        Row {
            anchors.right: parent.right
            spacing: 10
            Button {
                variant: "text"
                text: qsTr("Report a problem")
                onClicked: {
                    sheet.close()
                    Report.open()
                }
            }
            Button {
                variant: "text"
                text: qsTr("Check again")
                enabled: !Diagnostics.doctorBusy
                onClicked: Diagnostics.runDoctor()
            }
            Button { text: qsTr("Done"); onClicked: sheet.close() }
        }
    }
}
