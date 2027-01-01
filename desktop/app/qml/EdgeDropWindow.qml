// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The pill that slides out from the chosen screen edge when the user drags
// local file(s) (`CF_HDROP`) to that edge. Never takes keyboard focus and stays
// click-through (`WindowTransparentForInput`) while the native Win32
// IDropTarget beneath handles the drag-and-drop session.
Window {
    id: edgeDropWin
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    title: qsTr("NectarLink Drop")
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
    color: "transparent"
    visible: true

    readonly property int availW: Screen.desktopAvailableWidth > 0 ? Screen.desktopAvailableWidth : 1920
    readonly property int availH: Screen.desktopAvailableHeight > 0 ? Screen.desktopAvailableHeight : 1080
    property var workArea: AppController.workArea()
    readonly property int workAreaKey: Screen.desktopAvailableWidth * 100000 + Screen.desktopAvailableHeight
    onWorkAreaKeyChanged: workArea = AppController.workArea()
    readonly property real dpr: Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1
    readonly property real areaX: workArea && workArea.width ? workArea.x / dpr : Screen.virtualX
    readonly property real areaY: workArea && workArea.height ? workArea.y / dpr : Screen.virtualY
    readonly property real areaW: workArea && workArea.width ? workArea.width / dpr : availW
    readonly property real areaH: workArea && workArea.height ? workArea.height / dpr : availH

    readonly property string side: Preferences.screenEdgeDropSide === "left" ? "left" : "right"
    // Always set before the pill opens; "your phone" when there's no name.
    readonly property string phoneName: ClipboardOverlays.edgeDropPhoneName

    width: 296
    height: 64
    x: side === "left" ? areaX + 4 : areaX + areaW - width - 4
    y: areaY + Math.round((areaH - height) / 2)

    property bool positioned: false
    property bool dismissing: false
    readonly property bool shown: positioned && !dismissing && (ClipboardOverlays.edgeDropHovering || ClipboardOverlays.edgeDropSent)

    readonly property string pillLabel: {
        // Sent means handed to the transfer queue, which can still turn it
        // down, so it says "Sending". The count is dropped items: a folder is one.
        if (ClipboardOverlays.edgeDropSent) {
            const n = ClipboardOverlays.edgeDropFileCount
            return n > 1
                ? qsTr("Sending %n items to %1", "", n).arg(phoneName)
                : qsTr("Sending to %1").arg(phoneName)
        }
        if (!ClipboardOverlays.edgeDropOnline) {
            return qsTr("No phone connected")
        }
        return ClipboardOverlays.edgeDropOpenOnDevice
            ? qsTr("Drop to send and open on %1").arg(phoneName)
            : qsTr("Drop to send to %1").arg(phoneName)
    }

    function syncLifecycle() {
        if (ClipboardOverlays.edgeDropHovering) {
            dismissing = false
            confirmHideTimer.stop()
            closeDelayTimer.stop()
            return
        }
        if (ClipboardOverlays.edgeDropSent) {
            dismissing = false
            closeDelayTimer.stop()
            confirmHideTimer.restart()
            return
        }
        confirmHideTimer.stop()
        if (Theme.reduceMotion) {
            ClipboardOverlays.finishEdgeDropClose()
        } else {
            closeDelayTimer.restart()
        }
    }

    Component.onCompleted: {
        ClipboardOverlays.styleEdgeDropWindow()
        positioned = true
        Qt.callLater(() => ClipboardOverlays.styleEdgeDropWindow())
        syncLifecycle()
    }

    Connections {
        target: ClipboardOverlays
        function onEdgeDropHoveringChanged() { edgeDropWin.syncLifecycle() }
        function onEdgeDropSentChanged() { edgeDropWin.syncLifecycle() }
    }

    Timer {
        id: confirmHideTimer
        interval: 1500
        repeat: false
        onTriggered: {
            edgeDropWin.dismissing = true
            if (Theme.reduceMotion) {
                ClipboardOverlays.finishEdgeDropClose()
            } else {
                closeDelayTimer.restart()
            }
        }
    }

    Timer {
        id: closeDelayTimer
        // Once it has gone.
        interval: Theme.leaveTime + 10
        repeat: false
        onTriggered: ClipboardOverlays.finishEdgeDropClose()
    }

    Item {
        id: slideWrap
        anchors.fill: parent
        opacity: edgeDropWin.shown ? 1.0 : 0.0

        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: Theme.leaveTime; easing.type: Easing.OutCubic }
        }

        transform: Translate {
            x: edgeDropWin.shown ? 0 : (edgeDropWin.side === "left" ? -Theme.pageTravel : Theme.pageTravel)
            Behavior on x {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic }
            }
        }

        Rectangle {
            id: pill
            // The drag target follows the physical screen edge, not the text.
            LayoutMirroring.enabled: false
            anchors.verticalCenter: parent.verticalCenter
            anchors.right: edgeDropWin.side === "right" ? parent.right : undefined
            anchors.left: edgeDropWin.side === "left" ? parent.left : undefined
            anchors.rightMargin: 8
            anchors.leftMargin: 8
            width: Math.min(parent.width - 16, Math.max(196, contentRow.implicitWidth + 32))
            height: 46
            radius: Theme.pill(height)
            clip: true
            color: Theme.surfaceContainerHigh
            border.width: 1
            border.color: Theme.outlineVariant

            Behavior on width {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic }
            }

            GlassRim {
                radius: pill.radius
                strength: 1.1
            }

            Row {
                id: contentRow
                anchors.centerIn: parent
                spacing: 10

                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 28
                    height: 28
                    radius: Theme.pill(height)
                    // Sent: the theme's ink, never a success green.
                    color: ClipboardOverlays.edgeDropSent
                        ? Theme.primary
                        : Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.18)

                    Behavior on color {
                        enabled: !Theme.reduceMotion
                        ColorAnimation { duration: Theme.fadeFast }
                    }

                    Icon {
                        anchors.centerIn: parent
                        size: Theme.iconXs
                        name: ClipboardOverlays.edgeDropSent ? Icons.check : Icons.send
                        color: ClipboardOverlays.edgeDropSent ? Theme.primaryContent : Theme.primary
                    }
                }

                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.min(implicitWidth, edgeDropWin.width - 86)
                    elide: Text.ElideRight
                    role: "bodySmall"
                    weight: 600
                    color: Theme.surfaceContent
                    text: edgeDropWin.pillLabel
                }
            }
        }
    }
}
