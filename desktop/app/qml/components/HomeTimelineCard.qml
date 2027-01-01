// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's timeline card: recent items across devices.
HomeCardFrame {
    id: timelineHomeCard
    required property HomeLayoutController arrange

    readonly property var previewItems: {
        try {
            return ClipboardOverlays.timelinePreview.length > 0
                ? JSON.parse(ClipboardOverlays.timelinePreview) : []
        } catch (e) {
            return []
        }
    }
    readonly property var shownItems: previewItems.slice(0, arrange.countFor("timeline", size))
    SyncModel { id: listed }
    function syncItems() {
        listed.sync(shownItems.map((item, i) => item.id ? item : Object.assign({ id: "row" + i }, item)))
    }
    onShownItemsChanged: syncItems()
    Component.onCompleted: syncItems()
    headerActions: [
        Button {
            anchors.verticalCenter: parent.verticalCenter
            variant: "text"
            size: "sm"
            text: qsTranslate("HomePage", "View all")
            onClicked: AppController.currentPage = "timeline"
        }
    ]

    Column {
        width: parent.width
        spacing: 8
        Glides {}
        Txt {
            width: parent.width
            visible: timelineHomeCard.previewItems.length === 0
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTranslate("HomePage", "No recent activity")
        }
        Repeater {
            model: listed
            delegate: Item {
                id: previewRow
                required property string json
                readonly property var modelData: JSON.parse(json)
                width: parent.width
                height: 36
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: previewRow.modelData.title || ""
                Accessible.description: previewRow.modelData.subtitle || ""
                Accessible.onPressAction: AppController.currentPage = "timeline"
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        AppController.currentPage = "timeline"
                        event.accepted = true
                    }
                }

                Rectangle {
                    anchors.fill: parent
                    anchors.margins: -4
                    radius: Theme.radiusSm
                    color: previewHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    border.width: Theme.focusVisible(previewRow) ? 2 : 0
                    border.color: Theme.primary
                }

                Icon {
                    id: previewIcon
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: previewRow.modelData.kind === "file" ? Icons.folder
                        : previewRow.modelData.kind === "clip" ? Icons.clipboard
                        : previewRow.modelData.kind === "link" ? Icons.globe
                        : previewRow.modelData.kind === "photo" ? Icons.photo
                        : previewRow.modelData.kind === "recording" ? Icons.mic
                        : previewRow.modelData.kind === "message" ? Icons.messages
                        : Icons.mirror
                    color: Theme.primary
                }
                Column {
                    anchors.left: previewIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        weight: 600
                        elide: Text.ElideRight
                        text: previewRow.modelData.title || ""
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        muted: true
                        elide: Text.ElideRight
                        text: previewRow.modelData.subtitle || ""
                    }
                }
                HoverHandler { id: previewHover; cursorShape: Theme.controlCursor }
                TapHandler { onTapped: AppController.currentPage = "timeline" }
            }
        }
    }
}
