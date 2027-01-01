// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing's header: what plays and where (the Phone/PC switch), and its
// actions (open the app, play on the phone, artwork colours, the list, expand).
Item {
    id: headerBar
    required property Item card

    objectName: "playerHeader"
    width: parent.width
    height: 24
    // The Phone / PC words show only when they fit with the app's name
    // beside them; otherwise the switch is its icons. A narrow player
    // (Now playing beside the phone, a long language) ran the words
    // over the app name and the buttons.
    readonly property real room: width - rightHeaderActions.width - 6
    readonly property real iconPill: Theme.iconXs * 2 + 24 + 2 + 6
    // With every button showing, a narrow player cut the Phone / PC
    // switch off under them (#1207): the two extras (Play on phone and
    // the artwork colours) step aside first. From fixed sizes only, so
    // it never depends on the widths it changes.
    readonly property real keptActions: 34
        + (card.canOpenSourceApp && Preferences.mediaShowOpenApp ? 34 : 0)
        + (card.canList ? 34 : 0)
    readonly property bool extrasStepAside: card.sourceSwitch
        && width - keptActions - 6 < eqBars.width + 6 + iconPill + 2 * 34
    readonly property bool sourceWords: !card.sourceSwitch
        || room >= eqBars.width + 6 + iconPill + phoneSegLabel.implicitWidth + pcSegLabel.implicitWidth + 8 + 6 + 48

    Row {
        anchors.left: parent.left
        anchors.right: rightHeaderActions.left
        anchors.rightMargin: 6
        anchors.verticalCenter: parent.verticalCenter
        spacing: 6
        clip: true

        // 3-bar equalizer indicator (settles cleanly without continuous 60fps loop)
        Row {
            id: eqBars
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2
            height: 12
            Repeater {
                model: 3
                delegate: Rectangle {
                    id: eqBar
                    required property int index
                    width: 2.5
                    radius: 1.25
                    anchors.bottom: parent.bottom
                    color: card.playing ? Theme.primary : Theme.surfaceContentVariant
                    Behavior on color { ColorAnimation { duration: 200 } }
                    height: card.playing ? (eqBar.index === 1 ? 11.5 : (eqBar.index === 0 ? 7.5 : 9.5)) : 3.5
                    Behavior on height {
                        enabled: !Theme.reduceMotion
                        NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
                    }
                }
            }
        }

        // Single source badge OR interactive dual-source segmented pill ([Phone | This PC])
        Rectangle {
            id: sourcePill
            objectName: "sourcePill"
            anchors.verticalCenter: parent.verticalCenter
            height: 24
            width: card.sourceSwitch ? dualSourceRow.implicitWidth + 6 : singleSourceRow.implicitWidth + 12
            radius: 12
            color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.12 : 0.08)
            border.width: card.sourceSwitch ? 1 : 0
            border.color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.28)

            // Single source badge when only 1 device has media
            Row {
                id: singleSourceRow
                visible: !card.sourceSwitch
                anchors.centerIn: parent
                spacing: 4
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 16
                    name: card.isLocalPc ? Icons.desktop : Icons.phone
                    color: Theme.primary
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "caption"
                    size: 10
                    weight: 600
                    color: Theme.surfaceContent
                    text: card.isLocalPc ? qsTranslate("NowPlaying", "This PC") : qsTranslate("NowPlaying", "Phone")
                }
            }

            // Dual source segmented switcher when both Phone and PC have media
            Row {
                id: dualSourceRow
                visible: card.sourceSwitch
                anchors.centerIn: parent
                spacing: 2

                Rectangle {
                    id: phoneSeg
                    height: 20
                    width: phoneSegRow.implicitWidth + 12
                    radius: 10
                    color: !card.isLocalPc ? Theme.primary : "transparent"
                    border.width: Theme.focusVisible(phoneSeg) ? 2 : 0
                    border.color: Theme.primary
                    activeFocusOnTab: card.sourceSwitch || activeFocus
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTranslate("NowPlaying", "Phone")
                    Accessible.checkable: true
                    Accessible.checked: !card.isLocalPc
                    Accessible.onPressAction: card.switchSource("phone")
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            card.switchSource("phone")
                            event.accepted = true
                        }
                    }
                    Behavior on color { ColorAnimation { duration: 150 } }
                    Row {
                        id: phoneSegRow
                        anchors.centerIn: parent
                        spacing: 4
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: Theme.iconXs
                            name: Icons.phone
                            color: !card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                        }
                        Txt {
                            id: phoneSegLabel
                            objectName: "sourceWordPhone"
                            visible: headerBar.sourceWords
                            anchors.verticalCenter: parent.verticalCenter
                            role: "caption"
                            size: 10
                            weight: 600
                            color: !card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                            text: qsTranslate("NowPlaying", "Phone")
                        }
                    }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: card.switchSource("phone") }
                }

                Rectangle {
                    id: pcSeg
                    height: 20
                    width: pcSegRow.implicitWidth + 12
                    radius: 10
                    color: card.isLocalPc ? Theme.primary : "transparent"
                    border.width: Theme.focusVisible(pcSeg) ? 2 : 0
                    border.color: Theme.primary
                    activeFocusOnTab: card.sourceSwitch || activeFocus
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTranslate("NowPlaying", "This PC")
                    Accessible.checkable: true
                    Accessible.checked: card.isLocalPc
                    Accessible.onPressAction: card.switchSource("local")
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            card.switchSource("local")
                            event.accepted = true
                        }
                    }
                    Behavior on color { ColorAnimation { duration: 150 } }
                    Row {
                        id: pcSegRow
                        anchors.centerIn: parent
                        spacing: 4
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: Theme.iconXs
                            name: Icons.desktop
                            color: card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                        }
                        Txt {
                            id: pcSegLabel
                            visible: headerBar.sourceWords
                            anchors.verticalCenter: parent.verticalCenter
                            role: "caption"
                            size: 10
                            weight: 600
                            color: card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                            text: qsTranslate("NowPlaying", "PC")
                        }
                    }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: card.switchSource("local") }
                }
            }
        }

        Txt {
            objectName: "playerAppName"
            anchors.verticalCenter: parent.verticalCenter
            // What's left, never more: it used to keep 36 px even with
            // none left and ran under the buttons.
            width: Math.max(0, parent.width - eqBars.width - sourcePill.width - 12)
            // Rather none than "M…".
            visible: width >= Math.min(48, Math.ceil(implicitWidth))
            role: "caption"
            weight: 600
            color: card.playing ? Theme.primary : Theme.surfaceContentVariant
            text: card.app.length > 0 ? card.app : qsTranslate("NowPlaying", "Now playing")
            elide: Text.ElideRight
        }
    }

    Row {
        id: rightHeaderActions
        objectName: "headerActions"
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: 2

        IconButton {
            objectName: "openSourceAppBtn"
            visible: card.canOpenSourceApp && Preferences.mediaShowOpenApp
            width: 32; height: 32
            iconSize: Theme.iconMd
            iconPath: Icons.openExternal
            iconColor: Theme.surfaceContentVariant
            label: card.openAppLabel
            onClicked: card.openSourceApp()
        }

        // Play on phone: this PC's player, on the phone (streamed, or in the service's app).
        IconButton {
            objectName: "playOnPhoneBtn"
            visible: card.isLocalPc && MediaList.playOnPhoneName !== "" && !headerBar.extrasStepAside
            width: 32; height: 32
            iconSize: Theme.iconMd
            iconPath: Icons.phone
            iconColor: Theme.surfaceContentVariant
            label: qsTranslate("NowPlaying", "Play on %1").arg(MediaList.playOnPhoneName)
            onClicked: card.send("play_on_phone")
        }

        // Kept with Plain Now playing only while the Artwork colours are on, to turn them off.
        IconButton {
            objectName: "artworkSyncBtn"
            visible: !Theme.graphite && (!card.plain || Theme.isArtworkSeed) && !headerBar.extrasStepAside
            width: 32; height: 32
            iconSize: Theme.iconMd
            tonal: Theme.isArtworkSeed
            iconPath: Icons.colorSwatch
            iconColor: Theme.isArtworkSeed ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
            label: Theme.isArtworkSeed
                ? qsTranslate("NowPlaying", "Artwork color sync is on (click to turn off)")
                : qsTranslate("NowPlaying", "Sync app colors and blur to playing artwork")
            onClicked: {
                Preferences.seed = Theme.isArtworkSeed ? "wallpaper" : "artwork"
            }
        }

        IconButton {
            objectName: "playersListBtn"
            visible: card.canList
            width: 32; height: 32
            iconSize: Theme.iconMd
            tonal: card.listView
            iconPath: Icons.listBullets
            iconColor: card.listView ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
            label: card.listView ? qsTranslate("NowPlaying", "Show one player") : qsTranslate("NowPlaying", "Show all players")
            Accessible.checkable: true
            Accessible.checked: card.listView
            onClicked: Preferences.mediaView = card.listView ? "player" : "list"
        }

        IconButton {
            objectName: "expandMediaBtn"
            width: 32; height: 32
            iconSize: Theme.iconMd
            iconPath: card.expandedShown ? Icons.chevronUp : Icons.chevronDown
            iconColor: Theme.surfaceContentVariant
            label: Preferences.mediaLayout === "controls"
                ? (card.expandedShown ? qsTranslate("NowPlaying", "Hide volume") : qsTranslate("NowPlaying", "Show volume"))
                : (card.expandedShown ? qsTranslate("NowPlaying", "Compact player") : qsTranslate("NowPlaying", "More controls"))
            onClicked: card.toggleExpanded()
        }
    }
}
