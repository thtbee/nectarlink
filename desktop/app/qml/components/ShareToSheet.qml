// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Something was shared to NectarLink from another app, and there's more than
// one device it could go to, or it's a link clicked there: nothing is sent
// until a device is picked.
Sheet {
    id: sheet
    readonly property var request: {
        try { return ShareTo.waiting.length > 0 ? JSON.parse(ShareTo.waiting) : null } catch (e) { return null }
    }
    cardWidth: 420
    onRequestChanged: opened = request !== null
    Component.onCompleted: opened = request !== null
    onDismissed: ShareTo.cancel()

    Column {
        width: parent.width
        spacing: 14
        Txt {
            width: parent.width
            role: "headline"
            wrapMode: Text.WordWrap
            text: qsTr("Which device should get it?")
        }
        Txt {
            objectName: "shareToWhat"
            width: parent.width
            muted: true
            elide: Text.ElideMiddle
            textFormat: Text.PlainText
            text: sheet.request ? sheet.request.what : ""
        }
        ListView {
            id: list
            objectName: "shareToDevices"
            width: parent.width
            height: Math.min(contentHeight, 312)
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: sheet.request ? sheet.request.devices : []
            delegate: Item {
                id: row
                required property var modelData
                objectName: "shareTo:" + modelData.id
                width: ListView.view.width
                height: 52
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: modelData.name + ", " + status.text
                Accessible.onPressAction: ShareTo.pick(modelData.id)
                Keys.onPressed: (event) => {
                    if (event.isAutoRepeat) return
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        event.accepted = true
                        ShareTo.pick(modelData.id)
                    }
                }
                onActiveFocusChanged: if (activeFocus) ListView.view.positionViewAtIndex(index, ListView.Contain)
                required property int index

                Rectangle {
                    anchors.fill: parent
                    radius: Theme.radiusMd
                    color: hover.hovered
                        ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.08) : "transparent"
                    border.width: Theme.focusVisible(row) ? 2 : 0
                    border.color: Theme.primary
                    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
                }
                SettingsIcon {
                    id: glyph
                    anchors.left: parent.left
                    anchors.leftMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    width: 20
                    height: 20
                    source: row.modelData.kind === "tablet" ? StrokeIcons.settingsTablet
                        : row.modelData.kind === "pc" ? StrokeIcons.settingsPc : StrokeIcons.settingsPhone
                    color: Theme.surfaceContentVariant
                }
                Column {
                    anchors.left: glyph.right
                    anchors.leftMargin: 14
                    anchors.right: parent.right
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    Txt {
                        width: parent.width
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                        text: row.modelData.name
                    }
                    Txt {
                        id: status
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        elide: Text.ElideRight
                        text: row.modelData.online ? qsTr("Connected")
                            : Iphone.asleep(row.modelData.id) ? (Iphone.wakes(row.modelData.id) ? qsTr("Asleep: this PC wakes it") : qsTr("Asleep: it goes when you open NectarLink on it"))
                            : qsTr("Not connected: it goes when it's back")
                    }
                }
                HoverHandler { id: hover; cursorShape: Theme.controlCursor }
                TapHandler { onTapped: ShareTo.pick(row.modelData.id) }
            }
        }
        Row {
            anchors.right: parent.right
            Button {
                objectName: "shareToCancel"
                variant: "text"
                text: qsTr("Cancel")
                onClicked: ShareTo.cancel()
            }
        }
    }
}
