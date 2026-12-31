// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The compact Now playing flyout next to the tray icon (#657). It shows Home's
// NowPlaying card for the same player Home would show, and closes on Esc, focus
// loss or a click outside. Opened on hover or over a full-screen app, it stays
// unactivated until clicked, so it never takes focus by itself.
Window {
    id: flyoutWin
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    // Its size is fixed: its text keeps the design size whatever Text size says (#733).
    readonly property bool fixedText: true

    title: qsTr("NectarLink Now playing")
    property bool initialNoActivate: false
    property bool noActivate: initialNoActivate
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        | (noActivate ? Qt.WindowDoesNotAcceptFocus : 0)
    color: "transparent"
    visible: true

    signal closeRequested(bool fromFocusLoss)
    signal openAppRequested()

    property bool wasActive: false
    property bool dismissed: false
    readonly property alias keyFocusItem: keyRoot
    readonly property alias selection: mediaSel

    width: 364
    height: Math.max(96, Math.ceil(bodyCol.implicitHeight))

    onWidthChanged: reposition()
    onHeightChanged: reposition()

    NowPlayingSelection {
        id: mediaSel
        phoneDevice: "phone"
    }

    function phoneVolumeFor(devId) {
        if (!devId || devId === "local" || AppController.phoneTogglesRevision < 0)
            return 65
        try {
            const parsed = JSON.parse(AppController.phoneToggles(devId) || "{}")
            if (parsed && typeof parsed.volume === "number")
                return parsed.volume
        } catch (e) {}
        return 65
    }

    // Places the window next to the tray icon. The position comes from the app, in
    // logical pixels; on Windows the app then moves the native window exactly, which
    // also covers a tray on a monitor with a different scale.
    function reposition() {
        const w = Math.round(flyoutWin.width)
        const h = Math.round(flyoutWin.height)
        if (w <= 0 || h <= 0)
            return
        const pos = ClipboardOverlays.mediaFlyoutPosition(w, h)
        if (pos && pos.x !== undefined) {
            flyoutWin.x = pos.x
            flyoutWin.y = pos.y
        } else {
            flyoutWin.x = Screen.virtualX + Screen.desktopAvailableWidth - w - 12
            flyoutWin.y = Screen.virtualY + Screen.desktopAvailableHeight - h - 12
        }
        ClipboardOverlays.positionMediaFlyout(w, h)
    }

    function dismiss(fromFocusLoss) {
        if (dismissed)
            return
        dismissed = true
        hoverCloseTimer.stop()
        closeRequested(Boolean(fromFocusLoss))
        ClipboardOverlays.closeMediaFlyout(Boolean(fromFocusLoss))
    }

    function promote() {
        hoverCloseTimer.stop()
        noActivate = false
        ClipboardOverlays.activateMediaFlyout()
        requestActivate()
        keyRoot.forceActiveFocus()
    }

    onActiveChanged: {
        if (active)
            wasActive = true
        else if (wasActive && !ClipboardOverlays.mediaFlyoutNoActivate && !dismissed)
            dismiss(true)
    }

    onClosing: (close) => {
        if (!dismissed) {
            close.accepted = false
            dismiss(false)
        }
    }

    Component.onCompleted: {
        reposition()
        if (!initialNoActivate)
            promote()
    }

    Shortcut {
        sequences: [StandardKey.Cancel]
        onActivated: flyoutWin.dismiss(false)
    }

    // Opened on hover: closes shortly after the pointer leaves both the icon and the flyout.
    Timer {
        id: hoverCloseTimer
        interval: 420
        onTriggered: {
            if (ClipboardOverlays.mediaFlyoutHover && !windowHover.hovered)
                flyoutWin.dismiss(false)
        }
    }

    Connections {
        target: ClipboardOverlays
        function onMediaFlyoutHoverLeft() {
            if (ClipboardOverlays.mediaFlyoutHover && !windowHover.hovered)
                hoverCloseTimer.restart()
        }
        function onMediaFlyoutNoActivateChanged() {
            // Clicking the tray icon promotes a hover-opened flyout. Closing
            // also clears the flag, and a dismissal must never take focus.
            if (flyoutWin.dismissed || !ClipboardOverlays.mediaFlyoutOpen)
                return
            if (!ClipboardOverlays.mediaFlyoutNoActivate && flyoutWin.noActivate) {
                flyoutWin.noActivate = false
                flyoutWin.requestActivate()
                keyRoot.forceActiveFocus()
            }
        }
        function onMediaFlyoutRevisionChanged() {
            flyoutWin.reposition()
        }
    }

    FocusScope {
        id: keyRoot
        anchors.fill: parent
        focus: true
        Accessible.role: Accessible.Dialog
        Accessible.name: qsTr("Now playing")

        Keys.onEscapePressed: (event) => {
            event.accepted = true
            flyoutWin.dismiss(false)
        }

        HoverHandler {
            id: windowHover
            onHoveredChanged: {
                if (hovered)
                    hoverCloseTimer.stop()
                else if (ClipboardOverlays.mediaFlyoutHover)
                    hoverCloseTimer.restart()
            }
        }

        // The first click inside an unactivated flyout gives it focus and still
        // reaches the button or slider underneath.
        MouseArea {
            anchors.fill: parent
            z: 99
            enabled: flyoutWin.noActivate || ClipboardOverlays.mediaFlyoutHover
            acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
            onPressed: (mouse) => {
                flyoutWin.promote()
                mouse.accepted = false
            }
        }

        Rectangle {
            id: panel
            anchors.fill: parent
            objectName: "flyoutPanel"
            radius: Theme.graphite ? Theme.radiusMd : Theme.radiusXl
            // Plain Now playing (#909): a calm surface with a touch of the app's
            // accent instead of the artwork's glow. Graphite stays neutral.
            color: Preferences.mediaSolidColour && !Theme.graphite
                ? Qt.tint(Theme.surfaceContainer, Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.08 : 0.06))
                : Theme.surface
            border.width: 1
            border.color: Theme.outlineVariant
            clip: true

            // The card draws Glass's rim while a track shows; this covers the idle state.
            GlassRim {
                radius: panel.radius
                visible: Theme.glass && mediaSel.activeMediaRow < 0
            }

            Column {
                id: bodyCol
                width: parent.width

                // Another player shows: it comes in where the one before was. The
                // window has its new height at once.
                Connections {
                    target: mediaSel
                    function onActiveMediaRowChanged() { Qt.callLater(bodyCol.turn) }
                }
                property string turnedTo: ""
                function turn() {
                    const row = mediaSel.activeMediaRow
                    const shown = row >= 0 && players.count > row ? players.itemAt(row) : null
                    const now = shown ? shown.deviceId + "|" + shown.playerId : "none"
                    if (shown && turnedTo !== "" && turnedTo !== now)
                        shown.comeIn()
                    turnedTo = now
                }
                Component.onCompleted: Qt.callLater(turn)

                Repeater {
                    id: players
                    model: MediaList
                    delegate: NowPlaying {
                        required property int index
                        visible: MediaList.revision >= 0 && index === mediaSel.activeMediaRow
                        width: visible ? bodyCol.width : 0
                        // One surface: the panel draws the fill and the edge.
                        color: "transparent"
                        border.width: 0
                        radius: panel.radius
                        alwaysActive: true
                        hasMultipleSources: mediaSel.hasBothMedia
                        phoneVolume: AppController.phoneTogglesRevision >= 0 ? flyoutWin.phoneVolumeFor(deviceId) : 65
                        onSourceSelected: (src) => mediaSel.preferredMediaSource = src
                        pcPlayers: mediaSel.pcPlayers
                        onPlayerSelected: (id) => mediaSel.pickedLocalPlayer = id
                        allPlayers: mediaSel.allPlayers
                        listMaxRows: 3
                        onListPlayerPicked: (device, id) => mediaSel.pick(device, id)
                        onPlayerMoved: (id, to) => mediaSel.moveLocalPlayer(id, to)
                        onSourceAppOpened: flyoutWin.dismiss(false)
                    }
                }

                // Nothing playing on the phone or this PC.
                Item {
                    visible: mediaSel.activeMediaRow < 0
                    width: bodyCol.width
                    height: visible ? emptyRow.height + 28 : 0

                    Row {
                        id: emptyRow
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        y: 14
                        width: parent.width - 28
                        spacing: 10

                        Rectangle {
                            width: 40
                            height: 40
                            radius: Theme.radiusMd
                            color: Theme.secondaryContainer
                            anchors.verticalCenter: parent.verticalCenter

                            Icon {
                                anchors.centerIn: parent
                                size: 20
                                name: Icons.music
                                color: Theme.secondaryContainerContent
                            }
                        }

                        Column {
                            width: Math.max(0, parent.width - 50 - openAppBtn.width - 10)
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 2

                            Txt {
                                width: parent.width
                                role: "title"
                                size: 13
                                text: qsTr("Now playing")
                                elide: Text.ElideRight
                            }

                            Txt {
                                width: parent.width
                                role: "caption"
                                muted: true
                                text: qsTr("Nothing playing")
                                elide: Text.ElideRight
                            }
                        }

                        Button {
                            id: openAppBtn
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            text: qsTr("Open")
                            Accessible.name: qsTr("Open NectarLink")
                            onClicked: {
                                flyoutWin.dismiss(false)
                                flyoutWin.openAppRequested()
                            }
                        }
                    }
                }
            }
        }
    }
}
