// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// An album in the Photos album list (PhotosPage's AlbumRow).
Item {

    id: albumRow
    property string albumId
    property string title
    property int count: 0
    property string thumbUrl
    property bool selected: false
    signal clicked

    height: 54
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: albumRow.title + ", " + albumRow.count
    Accessible.selectable: true
    Accessible.selected: albumRow.selected
    Accessible.onPressAction: albumRow.clicked()
    Keys.onReturnPressed: albumRow.clicked()
    Keys.onEnterPressed: albumRow.clicked()
    Keys.onSpacePressed: albumRow.clicked()

    Rectangle {
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        anchors.topMargin: 2
        anchors.bottomMargin: 2
        radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
        color: albumRow.selected
            ? Theme.pageFill(Theme.secondaryContainer)
            : albumHover.hovered
              ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
              : "transparent"
        border.width: Theme.focusVisible(albumRow) ? 2 : (Theme.graphite && albumRow.selected ? 1 : 0)
        border.color: Theme.focusVisible(albumRow) ? Theme.primary : Theme.surfaceContent

        Item {
            id: coverBox
            anchors.left: parent.left
            anchors.leftMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            width: 36; height: 36
            Rectangle {
                anchors.fill: parent
                radius: Theme.radiusSm
                color: Theme.surfaceContainerHigh
                Icon {
                    anchors.centerIn: parent
                    size: 18
                    name: Icons.photo
                    color: Theme.surfaceContentVariant
                    visible: coverImg.status !== Image.Ready
                }
                RoundedImage {
                    id: coverImg
                    anchors.fill: parent
                    radius: Theme.radiusSm
                    sourceSize: Qt.size(72, 72)
                    source: albumRow.thumbUrl
                    visible: status === Image.Ready
                }
            }
        }

        Column {
            anchors.left: coverBox.right
            anchors.leftMargin: 10
            anchors.right: parent.right
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            spacing: 1
            Txt {
                width: parent.width
                role: "body"
                elide: Text.ElideRight
                color: albumRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                text: albumRow.title
            }
            Txt {
                width: parent.width
                role: "caption"
                muted: !albumRow.selected
                color: albumRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                text: Qt.locale().toString(albumRow.count)
            }
        }
    }

    HoverHandler { id: albumHover; cursorShape: Theme.controlCursor }
    TapHandler { onTapped: albumRow.clicked() }
}
