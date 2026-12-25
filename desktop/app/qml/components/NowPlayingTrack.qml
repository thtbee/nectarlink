// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing's artwork, title and artist, and the compact controls beside them.
Item {
    required property Item card

    property alias trackSwitchAnim: trackSwitchAnim
    width: parent.width
    height: Math.max(cover.height, metaCol.height)

    Rectangle {
        id: cover
        width: card.showExpandedControls ? 64 : 46
        height: width
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        radius: card.showExpandedControls ? Theme.radiusMd : Theme.radiusSm
        color: (card.art.length > 0 && artwork.status === Image.Ready) ? "transparent" : Theme.secondaryContainer
        scale: card.playing ? 1.0 : 0.95
        Behavior on scale {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: 200; easing.type: Easing.OutBack }
        }

        Icon {
            anchors.centerIn: parent
            size: card.showExpandedControls ? Theme.iconXl : Theme.iconMd
            visible: !(card.art.length > 0 && artwork.status === Image.Ready)
            name: Icons.music
            color: Theme.secondaryContainerContent
        }
        RoundedImage {
            id: artwork
            anchors.fill: parent
            radius: cover.radius
            source: card.art
            sourceSize: Qt.size(160, 160)
        }
        Accessible.role: Accessible.Button
        Accessible.name: card.canOpenSourceApp
            ? card.openAppLabel
            : (card.expandedShown ? qsTranslate("NowPlaying", "Compact player") : qsTranslate("NowPlaying", "More controls"))
        Accessible.onPressAction: card.canOpenSourceApp ? card.openSourceApp() : card.toggleExpanded()
        activeFocusOnTab: true
        Keys.onPressed: (event) => {
            if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                return
            event.accepted = true
            if (!event.isAutoRepeat)
                card.canOpenSourceApp ? card.openSourceApp() : card.toggleExpanded()
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            radius: cover.radius + 3
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(cover)
        }
        HoverHandler { cursorShape: Theme.controlCursor }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: card.canOpenSourceApp ? card.openSourceApp() : card.toggleExpanded()
        }
    }

    Column {
        id: metaCol
        objectName: "mediaMetaColumn"
        anchors.left: cover.right
        anchors.leftMargin: 11
        anchors.right: compactControls.visible ? compactControls.left : parent.right
        anchors.rightMargin: compactControls.visible ? 6 : 0
        anchors.verticalCenter: parent.verticalCenter
        spacing: card.showExpandedControls ? 3 : 1
        transform: Translate { id: metaSlide; x: 0 }
        activeFocusOnTab: card.canOpenSourceApp || activeFocus
        Accessible.role: card.canOpenSourceApp ? Accessible.Button : Accessible.Grouping
        Accessible.name: card.canOpenSourceApp ? card.openAppLabel : ""
        Accessible.onPressAction: if (card.canOpenSourceApp) card.openSourceApp()
        Keys.onPressed: (event) => {
            if (card.canOpenSourceApp
                && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                card.openSourceApp()
                event.accepted = true
            }
        }

        HoverHandler {
            enabled: card.canOpenSourceApp
            cursorShape: card.canOpenSourceApp ? Theme.controlCursor : Qt.ArrowCursor
        }
        TapHandler {
            enabled: card.canOpenSourceApp
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: card.openSourceApp()
        }

        ParallelAnimation {
            id: trackSwitchAnim
            NumberAnimation {
                target: metaCol
                property: "opacity"
                from: 0.25
                to: 1.0
                duration: 210
                easing.type: Easing.OutCubic
            }
            NumberAnimation {
                target: metaSlide
                property: "x"
                from: 8
                to: 0
                duration: 220
                easing.type: Easing.OutCubic
            }
        }

        Txt {
            width: parent.width
            role: "title"
            size: card.showExpandedControls ? 14 : 13
            text: card.title.length > 0 ? card.title : card.app
            elide: Text.ElideRight
            maximumLineCount: card.showExpandedControls ? 2 : 1
            wrapMode: card.showExpandedControls ? Text.WordWrap : Text.NoWrap
        }
        Txt {
            width: parent.width
            visible: card.artist.length > 0
            role: "bodySmall"
            size: card.showExpandedControls ? 12 : 11
            muted: true
            text: card.artist
            elide: Text.ElideRight
        }
    }

    // Inline compact transport controls (shown when compact; -10s/+10s appear in Controls/Full)
    Row {
        id: compactControls
        objectName: "compactMediaControls"
        // Media controls keep their order in a right-to-left language.
        layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
        visible: !card.showExpandedControls
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2

        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 36; height: 36
            iconSize: Theme.iconMd
            iconFilled: true
            iconPath: Icons.skipPrevious
            label: qsTranslate("NowPlaying", "Previous")
            enabled: card.canPrevious
            onClicked: card.send("previous")
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 40; height: 40
            iconSize: Theme.iconLg
            iconFilled: true
            iconOpticalX: card.playing ? 0 : 1
            tonal: true
            iconPath: card.playing ? Icons.pause : Icons.play
            label: card.playing ? qsTranslate("NowPlaying", "Pause") : qsTranslate("NowPlaying", "Play")
            enabled: card.playing ? card.canPause : card.canPlay
            onClicked: card.send(card.playing ? "pause" : "play")
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 36; height: 36
            iconSize: Theme.iconMd
            iconFilled: true
            iconPath: Icons.skipNext
            label: qsTranslate("NowPlaying", "Next")
            enabled: card.canNext
            onClicked: card.send("next")
        }
    }
}
