// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Notifications from the last day that are gone from the phone, with search.
Sheet {
    id: historySheet
    required property Item page

    property alias historySearch: historySearch
    cardWidth: 560
    Column {
        width: parent.width
        spacing: 12
        Item {
            width: parent.width
            height: Math.max(historyTitle.height, clearHistory.height)
            Txt { id: historyTitle; anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter; text: qsTranslate("HomePage", "Notification history"); role: "headline" }
            Button {
                id: clearHistory
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: NotificationHistory.count > 0
                variant: "text"
                size: "sm"
                text: qsTranslate("HomePage", "Clear history")
                onClicked: NotificationList.clearHistory()
            }
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "bodySmall"
            muted: true
            text: NotificationHistory.count > 0
                  ? qsTranslate("HomePage", "Dismissed notifications from the last 24 hours.")
                  : qsTranslate("HomePage", "No recent notifications.")
        }
        // Search: by app, title or text, ignoring case.
        Rectangle {
            width: parent.width
            height: 40
            visible: NotificationHistory.count > 0
            radius: Theme.graphite ? Theme.radiusSm : height / 2
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
            border.width: historySearch.activeFocus ? 2 : 1
            border.color: historySearch.activeFocus ? Theme.primary : Theme.outlineVariant
            Icon {
                id: searchIcon
                anchors.left: parent.left
                anchors.leftMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                size: 20
                name: Icons.search
                color: Theme.surfaceContentVariant
            }
            TextInput {
                id: historySearch
                readonly property string query: text.trim().toLocaleLowerCase()
                function matches(fields) {
                    return query.length === 0 || fields.join(" ").toLocaleLowerCase().indexOf(query) >= 0
                }
                anchors.left: searchIcon.right
                anchors.leftMargin: 10
                anchors.right: parent.right
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                font.family: Theme.fontUi
                font.variableAxes: Theme.fieldAxes
                font.pixelSize: Theme.textPx(14)
                renderType: Theme.textRenderType
                color: Theme.surfaceContent
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.primaryContainerContent
                clip: true
                Keys.onEscapePressed: (event) => {
                    // Clears first; a second Escape closes the sheet.
                    event.accepted = text.length > 0
                    text = ""
                }
                Accessible.name: qsTranslate("HomePage", "Search notification history")
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    visible: Theme.hintShown(historySearch)
                    role: "body"
                    muted: true
                    text: qsTranslate("HomePage", "Search notification history")
                }
            }
        }
        Flickable {
            width: parent.width
            height: Math.min(historyColumn.height, page.height - 260)
            contentHeight: historyColumn.height
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            Column {
                id: historyColumn
                width: parent.width
                Repeater {
                    model: historySheet.opened ? NotificationHistory : null
                    delegate: HistoryItem {
                        required property string deviceId
                        required property string app
                        width: historyColumn.width
                        visible: historySearch.matches([appName, title, text, sub])
                        canOpenApp: (AppController.capsRevision >= 0
                            && AppController.featureState(deviceId, "mirroring.app_windows").state === "available")
                            && app.length > 0
                        onOpenAppRequested: {
                            historySheet.close()
                            Mirror.startApp(deviceId, app, appName.length > 0 ? appName : app)
                        }
                    }
                }
            }
        }
        Txt {
            width: parent.width
            visible: historySearch.query.length > 0 && historyColumn.height === 0
            horizontalAlignment: Text.AlignHCenter
            role: "body"
            muted: true
            text: qsTranslate("HomePage", "Nothing matches “%1”.").arg(historySearch.text.trim())
        }
        Row {
            anchors.right: parent.right
            Button { text: qsTranslate("HomePage", "Done"); onClicked: historySheet.close() }
        }
    }
}
