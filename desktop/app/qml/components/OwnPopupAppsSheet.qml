// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Notifications › Pop-ups that stay: the phone apps whose
// notifications pop up as NectarLink's own. Those that don't pop up at all by
// their rule aren't offered.
Sheet {
    id: sheet
    cardWidth: 460

    readonly property var apps: {
        try {
            return JSON.parse(NotificationList.apps).filter(a => a.rule !== "quiet" && a.rule !== "hidden")
        } catch (e) {
            return []
        }
    }

    Column {
        width: parent.width
        spacing: 12

        Txt {
            width: parent.width
            text: qsTranslate("SettingsPage", "Pop-ups that stay")
            role: "headline"
            wrapMode: Text.WordWrap
        }
        Txt {
            width: parent.width
            objectName: "ownPopupsWait"
            text: sheet.apps.length > 0
                ? (OwnPopups.tellsFullScreen
                    ? qsTr("They wait while the PC is locked or on Do Not Disturb, and while an app is full screen.")
                    : qsTr("They wait while the PC is locked or on Do Not Disturb. A full-screen app covers them: you hear the sound, and they show afterwards."))
                : qsTr("An app is listed here once it has sent a notification.")
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
        }

        Item {
            width: parent.width
            height: list.height
            visible: sheet.apps.length > 0

            ListView {
                id: list
                objectName: "ownPopupApps"
                width: parent.width
                height: Math.min(360, contentHeight)
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: SyncModel { rows: sheet.apps.map(a => Object.assign({ id: a.app }, a)) }
                Accessible.role: Accessible.List
                Accessible.name: qsTranslate("SettingsPage", "Pop-ups that stay")

                delegate: Item {
                    id: entry
                    required property string json
                    readonly property var app: JSON.parse(json)
                    width: ListView.view.width
                    height: 48

                    AppIcon {
                        id: icon
                        anchors.left: parent.left
                        anchors.leftMargin: 4
                        anchors.verticalCenter: parent.verticalCenter
                        width: 28
                        height: 28
                        base: entry.app.icon || ""
                        name: entry.app.name || ""
                    }
                    Txt {
                        anchors.left: icon.right
                        anchors.leftMargin: 14
                        anchors.right: toggle.left
                        anchors.rightMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        role: "body"
                        text: entry.app.name || ""
                        elide: Text.ElideRight
                    }
                    Toggle {
                        id: toggle
                        objectName: "ownPopup:" + entry.app.app
                        anchors.right: parent.right
                        anchors.rightMargin: 14
                        anchors.verticalCenter: parent.verticalCenter
                        label: entry.app.name || ""
                        checked: entry.app.ownPopups === true
                        onToggled: (on) => NotificationList.setOwnPopups(entry.app.app, on)
                    }
                }
            }
            ScrollRail { flick: list; inset: 2 }
        }

        Row {
            anchors.right: parent.right
            Button {
                text: qsTranslate("NotificationAppSheet", "Done")
                onClicked: sheet.close()
            }
        }
    }
}
