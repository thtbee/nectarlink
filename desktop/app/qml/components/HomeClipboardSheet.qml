// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The clipboard history from Home, with search: send, copy, pin or delete a clip.
Sheet {
    id: clipboardSheet
    required property Item page

    property alias clipboardSearch: clipboardSearch
    objectName: "homeClipboardSheet"
    cardWidth: 560
    Column {
        width: parent.width
        spacing: 12
        Item {
            width: parent.width
            height: Math.max(clipboardTitle.height, clearClipboard.height)
            Txt { id: clipboardTitle; anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter; text: qsTranslate("HomePage", "Clipboard history"); role: "headline" }
            Button {
                id: clearClipboard
                objectName: "homeClearClipboard"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                // Pinned clips stay, as on the Shelf (#1303): with only those,
                // there's nothing to clear.
                visible: ClipboardHistory.unpinnedCount > 0
                variant: "text"
                size: "sm"
                text: qsTranslate("HomePage", "Clear history")
                onClicked: ClipboardOverlays.clearUnpinnedClipboardHistory()
            }
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "bodySmall"
            muted: true
            text: ClipboardHistory.count > 0
                  ? qsTranslate("HomePage", "Recent shared clips.")
                  : qsTranslate("HomePage", "No shared clips yet.")
        }
        Rectangle {
            width: parent.width
            height: 40
            visible: ClipboardHistory.count > 0
            radius: Theme.graphite ? Theme.radiusSm : height / 2
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
            border.width: clipboardSearch.activeFocus ? 2 : 1
            border.color: clipboardSearch.activeFocus ? Theme.primary : Theme.outlineVariant
            Icon {
                id: clipSearchIcon
                anchors.left: parent.left
                anchors.leftMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                size: 20
                name: Icons.search
                color: Theme.surfaceContentVariant
            }
            Field {
                id: clipboardSearch
                readonly property string query: text.trim().toLocaleLowerCase()
                function matches(fields) {
                    return query.length === 0 || fields.join(" ").toLocaleLowerCase().indexOf(query) >= 0
                }
                anchors.left: clipSearchIcon.right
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
                    event.accepted = text.length > 0
                    text = ""
                }
                Accessible.name: qsTranslate("HomePage", "Search clipboard history")
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    visible: Theme.hintShown(clipboardSearch)
                    role: "body"
                    muted: true
                    text: qsTranslate("HomePage", "Search clipboard history")
                }
            }
        }
        Flickable {
            id: clipboardFlick
            width: parent.width
            height: Math.min(clipboardColumn.height, page.height - 260)
            contentHeight: clipboardColumn.height
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            // On the view: the Column would place a sibling as a row of its own.
            ScrollRail { flick: clipboardFlick; parent: clipboardFlick }
            Column {
                id: clipboardColumn
                width: parent.width
                // Results are there at once while you search, and a very long
                // history as it's opened.
                Glides {
                    moves: clipboardSheet.opened && !clipboardSheet.moving
                           && clipboardSearch.query.length === 0 && ClipboardHistory.count <= 60
                }
                Repeater {
                    model: clipboardSheet.opened ? ClipboardHistory : null
                    delegate: Item {
                        id: clipRow
                        required property int index
                        required property string clipId
                        required property string kind
                        required property string text
                        required property string imageDataUrl
                        required property string deviceName
                        required property bool incoming
                        required property real timestamp
                        required property bool pinned
                        readonly property string sourceLabel: clipRow.incoming
                            ? (clipRow.deviceName ? qsTranslate("HomePage", "From %1").arg(clipRow.deviceName) : qsTranslate("HomePage", "From phone"))
                            : (clipRow.deviceName ? qsTranslate("HomePage", "Sent to %1").arg(clipRow.deviceName) : qsTranslate("HomePage", "From this PC"))
                        readonly property string timeLabel: page.relativeTime(clipRow.timestamp || 0)
                        width: clipboardColumn.width
                        visible: clipboardSearch.matches([
                            clipRow.text,
                            sourceLabel,
                            clipRow.kind === "image" ? qsTranslate("HomePage", "Image") : ""
                        ])
                        height: visible ? Math.max(clipIconBox.height, clipContent.height, clipActions.height) + 20 : 0

                        Divider {
                            width: parent.width
                            visible: clipRow.index > 0
                        }

                        Item {
                            objectName: "homeClipCopyArea_" + clipRow.clipId
                            anchors.left: parent.left
                            anchors.right: clipActions.left
                            anchors.top: parent.top
                            anchors.bottom: parent.bottom
                            TapHandler {
                                onDoubleTapped: ClipboardOverlays.copyClipboardHistory(clipRow.clipId)
                            }
                        }

                        Item {
                            id: clipIconBox
                            anchors.left: parent.left
                            anchors.leftMargin: 4
                            y: 12
                            width: 28; height: 28
                            Icon {
                                anchors.centerIn: parent
                                size: 20
                                name: clipRow.pinned
                                      ? Icons.pin
                                      : (clipRow.incoming ? Icons.phone : Icons.laptop)
                                color: clipRow.pinned ? Theme.primary : Theme.surfaceContentVariant
                            }
                        }

                        Column {
                            id: clipContent
                            anchors.left: clipIconBox.right
                            anchors.leftMargin: 12
                            anchors.right: clipActions.left
                            anchors.rightMargin: 8
                            y: 10
                            spacing: 4
                            Txt {
                                width: parent.width
                                role: "caption"
                                muted: true
                                text: [
                                    clipRow.sourceLabel,
                                    clipRow.timeLabel,
                                    clipRow.pinned ? qsTranslate("HomePage", "Pinned") : ""
                                ].filter(s => s.length > 0).join(" · ")
                                elide: Text.ElideRight
                            }
                            Txt {
                                width: parent.width
                                visible: clipRow.kind === "text" && Boolean(clipRow.text)
                                role: "bodySmall"
                                text: clipRow.text
                                wrapMode: Text.Wrap
                                maximumLineCount: 3
                                elide: Text.ElideRight
                            }
                            Rectangle {
                                visible: clipRow.kind === "image"
                                width: Math.min(parent.width, 180)
                                height: 88
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerLow
                                border.width: 1
                                border.color: Theme.outlineVariant
                                clip: true
                                FittedImage {
                                    anchors.fill: parent
                                    anchors.margins: 4
                                    source: clipRow.imageDataUrl
                                    readSize: Qt.size(360, 176)
                                }
                            }
                        }

                        Row {
                            id: clipActions
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 4
                            IconButton {
                                visible: page.currentDeviceId.length > 0
                                         && clipRow.kind === "text"
                                         && Boolean(clipRow.text)
                                         && AppController.isHandoffText(clipRow.text)
                                iconPath: Icons.globe
                                label: qsTranslate("HomePage", "Open on phone")
                                onClicked: {
                                    clipboardSheet.close()
                                    AppController.openLinkOn(page.currentDeviceId, clipRow.text)
                                }
                            }
                            IconButton {
                                visible: page.currentDeviceId.length > 0
                                iconPath: Icons.send
                                label: qsTranslate("HomePage", "Send to phone")
                                onClicked: {
                                    clipboardSheet.close()
                                    ClipboardOverlays.sendClipboardHistory(page.currentDeviceId, clipRow.clipId)
                                }
                            }
                            IconButton {
                                iconPath: Icons.copy
                                label: qsTranslate("HomePage", "Copy")
                                onClicked: ClipboardOverlays.copyClipboardHistory(clipRow.clipId)
                            }
                            IconButton {
                                iconPath: Icons.pin
                                iconColor: clipRow.pinned ? Theme.primary : Theme.surfaceContentVariant
                                label: clipRow.pinned ? qsTranslate("HomePage", "Unpin") : qsTranslate("HomePage", "Pin")
                                onClicked: ClipboardOverlays.pinClipboardHistory(clipRow.clipId, !clipRow.pinned)
                            }
                            IconButton {
                                iconPath: Icons.trash
                                label: qsTranslate("HomePage", "Delete")
                                onClicked: ClipboardOverlays.deleteClipboardHistory(clipRow.clipId)
                            }
                        }
                    }
                }
            }
        }
        Txt {
            width: parent.width
            visible: clipboardSearch.query.length > 0 && clipboardColumn.height === 0
            horizontalAlignment: Text.AlignHCenter
            role: "body"
            muted: true
            text: qsTranslate("HomePage", "Nothing matches “%1”.").arg(clipboardSearch.text.trim())
        }
        Row {
            anchors.right: parent.right
            Button { text: qsTranslate("HomePage", "Done"); onClicked: clipboardSheet.close() }
        }
    }
}
