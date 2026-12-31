// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Fast, keyboard-first Command Palette modal overlay (PLAN.md §3.9 / §3.11 P1).
// Loaded lazily via a Loader in MainWindow.qml only while open, so it costs
// zero memory and zero CPU while closed.
ModalLayer {
    // Not "palette": every Item has a property of that name (its colors),
    // which a row would find first.
    id: commandPalette
    initialFocus: searchInput
    anchors.fill: parent
    z: 150
    // A sheet opening over the palette (a phone's prompt) closes it: the
    // sheet is drawn below the palette, so it mustn't take the keyboard unseen.
    closesWhenCovered: true
    onCoveredByModal: AppController.closeCommandPalette()

    // Closed, it answers nothing any more; it's seen until it has faded.
    property bool opened: true
    modalActive: opened && visible
    readonly property alias shown: pop.shown
    function open() {
        searchInput.text = ""
        selectedIndex = 0
        PaletteResults.search("")
        opened = true
    }
    function close() { opened = false }

    property int selectedIndex: 0
    // The arrow keys and the pointer take the mark along; new results have it at once.
    property bool stepping: false
    readonly property int resultCount: PaletteResults.count
    // Where the pointer last was over the results (scene), or null.
    property var pointerAt: null

    // The pointer selects the row it's on when it moves, not when a row
    // comes under it: the results change and scroll while it rests there.
    function pointerOver(index, position) {
        const moved = pointerAt !== null && (position.x !== pointerAt.x || position.y !== pointerAt.y)
        pointerAt = Qt.point(position.x, position.y)
        if (moved) {
            stepping = true
            selectedIndex = index
        }
    }

    // The arrow keys: `step` rows on, around the ends.
    function moveSelection(step) {
        if (resultCount === 0)
            return
        stepping = true
        selectedIndex = (selectedIndex + step + resultCount) % resultCount
        resultsList.positionViewAtIndex(selectedIndex, ListView.Contain)
        const row = resultsList.itemAtIndex(selectedIndex)
        // The keyboard stays in the box, so the row has to be said.
        if (row && typeof searchInput.Accessible.announce === "function")
            searchInput.Accessible.announce(row.Accessible.name)
    }

    onResultCountChanged: {
        if (selectedIndex >= resultCount)
            selectedIndex = Math.max(0, resultCount - 1)
    }

    function runSelected() {
        if (resultCount === 0)
            return
        const id = PaletteResults.idAt(Math.max(0, Math.min(selectedIndex, resultCount - 1)))
        if (id)
            AppController.runCommandPalette(id)
    }

    Component.onCompleted: {
        PaletteResults.search("")
        Qt.callLater(() => AppController.noteCommandPaletteShown())
    }

    Shortcut {
        sequence: "Esc"
        enabled: commandPalette.topmost
        onActivated: AppController.closeCommandPalette()
    }

    MouseArea {
        anchors.fill: parent
        enabled: commandPalette.opened
        acceptedButtons: Qt.NoButton
        hoverEnabled: true
        onWheel: (wheel) => wheel.accepted = true
    }
    TapHandler {
        enabled: commandPalette.opened
        acceptedButtons: Qt.AllButtons
        gesturePolicy: TapHandler.WithinBounds
    }

    Rectangle {
        id: scrim
        anchors.fill: parent
        color: Theme.scrim
        opacity: pop.opacity
        TapHandler {
            enabled: commandPalette.opened
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onTapped: (eventPoint) => {
                const p = card.mapFromItem(scrim, eventPoint.position)
                const inside = p.x >= 0 && p.y >= 0 && p.x <= card.width && p.y <= card.height
                if (!inside)
                    AppController.closeCommandPalette()
            }
        }
    }

    // In a short window the card can reach the top bar: there it's the card, not a drag handle.
    CaptionHole { target: card }

    PopOut {
        id: pop
        open: commandPalette.opened
        // Out of its search box.
        origin: Qt.point(width / 2, 27)
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.max(56, Math.round(parent.height * 0.12))
        width: Math.min(580, parent.width - 48)
        height: cardColumn.height
    }
    Rectangle {
        id: card
        objectName: "commandPaletteCard"
        parent: pop.place
        anchors.fill: parent
        radius: Theme.radiusLg
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.outlineVariant
        clip: true

        Column {
            id: cardColumn
            width: parent.width

            // ---- Search bar ----
            Item {
                width: parent.width
                height: 54

                Icon {
                    id: searchIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 18
                    anchors.verticalCenter: parent.verticalCenter
                    size: 20
                    name: Icons.search
                    color: Theme.surfaceContentVariant
                }

                Item {
                    anchors.left: searchIcon.right
                    anchors.leftMargin: 12
                    anchors.right: escBadge.left
                    anchors.rightMargin: 10
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom

                    Field {
                        id: searchInput
                        objectName: "commandSearch"
                        anchors.fill: parent
                        verticalAlignment: TextInput.AlignVCenter
                        font.pixelSize: Theme.textPx(15)
                        hint: qsTr("Type a command, setting, contact or app…")
                        Accessible.name: qsTr("Command palette search")

                        onTextChanged: {
                            commandPalette.stepping = false
                            commandPalette.selectedIndex = 0
                            PaletteResults.search(searchInput.text)
                        }

                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Down) {
                                commandPalette.moveSelection(1)
                                event.accepted = true
                            } else if (event.key === Qt.Key_Up) {
                                commandPalette.moveSelection(-1)
                                event.accepted = true
                            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                commandPalette.runSelected()
                                event.accepted = true
                            } else if (event.key === Qt.Key_Escape) {
                                AppController.closeCommandPalette()
                                event.accepted = true
                            }
                        }
                    }
                }

                Rectangle {
                    id: escBadge
                    anchors.right: parent.right
                    anchors.rightMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    width: escLabel.implicitWidth + 12
                    height: 22
                    radius: Theme.radiusXs
                    color: Theme.surfaceContainerHighest
                    border.width: 1
                    border.color: Theme.outlineVariant
                    activeFocusOnTab: true

                    function activate() {
                        if (searchInput.text.length > 0) {
                            searchInput.text = ""
                            searchInput.forceActiveFocus()
                        } else {
                            AppController.closeCommandPalette()
                        }
                    }

                    Accessible.role: Accessible.Button
                    Accessible.name: searchInput.text.length > 0 ? qsTr("Clear search") : qsTr("Close command palette")
                    Accessible.onPressAction: escBadge.activate()

                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            escBadge.activate()
                            event.accepted = true
                        }
                    }

                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: -3
                        radius: parent.radius + 3
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.primary
                        visible: Theme.focusVisible(escBadge)
                    }

                    Txt {
                        id: escLabel
                        anchors.centerIn: parent
                        text: searchInput.text.length > 0 ? qsTr("Clear") : qsTr("Esc")
                        role: "caption"
                        size: 11
                        muted: true
                    }

                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: escBadge.activate() }
                }
            }

            Divider { width: parent.width }

            // ---- Results list ----
            Item {
                width: parent.width
                height: commandPalette.resultCount > 0 ? Math.min(resultsList.contentHeight + 12, 360) : 72

                WheelScroll { flick: resultsList }
                ListView {
                    id: resultsList
                    anchors.fill: parent
                    anchors.margins: 6
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    visible: commandPalette.resultCount > 0
                    model: PaletteResults
                    spacing: 2

                    // Behind the rows, and scrolls with them. They're all as high,
                    // so it's known where one is before it's built.
                    Marker {
                        parent: resultsList.contentItem
                        objectName: "commandPaletteMark"
                        moves: commandPalette.stepping
                        at: commandPalette.resultCount > 0 ? {
                            key: commandPalette.selectedIndex,
                            x: 0,
                            y: resultsList.originY + commandPalette.selectedIndex * (52 + resultsList.spacing),
                            width: resultsList.width,
                            height: 52
                        } : null
                        radius: Theme.radiusSm
                        color: Theme.secondaryContainer
                    }

                    delegate: Rectangle {
                        id: row
                        objectName: "commandPaletteRow_" + index
                        required property int index
                        required property string itemId
                        required property string title
                        required property string subtitle
                        required property string category
                        required property string icon
                        required property string badge
                        readonly property bool selected: index === commandPalette.selectedIndex

                        width: resultsList.width
                        height: 52
                        radius: Theme.radiusSm
                        color: rowHover.hovered && !selected ? Theme.surfaceContainerHighest : "transparent"

                        Accessible.role: Accessible.ListItem
                        Accessible.name: row.title + (row.subtitle ? ", " + row.subtitle : "")
                        Accessible.selectable: true
                        Accessible.selected: row.selected
                        Accessible.onPressAction: {
                            commandPalette.selectedIndex = row.index
                            AppController.runCommandPalette(row.itemId)
                        }

                        HoverHandler {
                            id: rowHover
                            cursorShape: Qt.PointingHandCursor
                            onPointChanged: if (hovered) commandPalette.pointerOver(row.index, point.scenePosition)
                        }

                        TapHandler {
                            onTapped: {
                                commandPalette.selectedIndex = row.index
                                AppController.runCommandPalette(row.itemId)
                            }
                        }

                        Rectangle {
                            id: iconBox
                            anchors.left: parent.left
                            anchors.leftMargin: 10
                            anchors.verticalCenter: parent.verticalCenter
                            width: 32
                            height: 32
                            radius: Theme.radiusSm
                            color: row.selected ? Theme.primaryContainer : Theme.surfaceContainerHighest

                            Icon {
                                anchors.centerIn: parent
                                size: 18
                                name: (row.icon && Icons[row.icon])
                                    ? Icons[row.icon]
                                    : Icons.terminal
                                color: row.selected ? Theme.primaryContainerContent : Theme.surfaceContent
                            }
                        }

                        Column {
                            anchors.left: iconBox.right
                            anchors.leftMargin: 12
                            anchors.right: badgePill.visible ? badgePill.left : parent.right
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 1

                            Txt {
                                width: parent.width
                                text: row.title
                                role: "label"
                                verbatim: true
                                size: 14
                                color: row.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                            }

                            Txt {
                                width: parent.width
                                visible: row.subtitle.length > 0
                                text: row.subtitle
                                role: "caption"
                                size: 12
                                muted: !row.selected
                                color: row.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                            }
                        }

                        Rectangle {
                            id: badgePill
                            readonly property string badgeText: row.badge.length > 0 ? row.badge : row.category
                            visible: badgeText.length > 0
                            anchors.right: parent.right
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            width: badgeLabel.implicitWidth + 14
                            height: 22
                            radius: Theme.pill(height)
                            color: row.selected ? Theme.surfaceContainerHigh : Theme.surfaceContainerHighest

                            Txt {
                                id: badgeLabel
                                anchors.centerIn: parent
                                text: badgePill.badgeText
                                role: "caption"
                                size: 11
                                muted: true
                            }
                        }
                    }
                }

                Txt {
                    anchors.centerIn: parent
                    visible: commandPalette.resultCount === 0
                    text: qsTr("No matching commands")
                    role: "body"
                    muted: true
                }
            }

            Divider { width: parent.width }

            // ---- Footer ----
            Item {
                width: parent.width
                height: 32

                Txt {
                    anchors.left: parent.left
                    anchors.leftMargin: 16
                    anchors.right: ownKeys.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("↑↓ to navigate · Enter to run · Esc to close")
                    role: "caption"
                    size: 11
                    muted: true
                }

                Txt {
                    id: ownKeys
                    anchors.right: parent.right
                    anchors.rightMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    text: Format.keys(Qt.platform.os !== "osx" && Preferences.commandPaletteHotkey.length > 0
                        ? Preferences.commandPaletteHotkey : "Ctrl+K")
                    role: "caption"
                    size: 11
                    muted: true
                }
            }
        }
    }
}
