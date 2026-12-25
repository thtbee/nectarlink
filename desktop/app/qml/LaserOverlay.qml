// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Click-through, always-on-top laser pointer dot controlled by a paired phone
// in presentation mode (docs/protocol/remote.md).
Window {
    id: overlay
    objectName: "nectarLaser"
    property bool layerReady: false
    Component.onCompleted: {
        ClipboardOverlays.styleShelfWindow()
        layerReady = true
    }

    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        | Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
    color: "transparent"
    width: 56
    height: 56
    visible: layerReady && dotRoot.opacity > 0.01

    readonly property int targetX: Math.round(ClipboardOverlays.laserX * Math.max(1, Screen.width) - width / 2)
    readonly property int targetY: Math.round(ClipboardOverlays.laserY * Math.max(1, Screen.height) - height / 2)
    function updateLayer() { ClipboardOverlays.styleShelfWindow() }
    onTargetXChanged: if (layerReady && AppController.layerShellSupported) Qt.callLater(updateLayer)
    onTargetYChanged: if (layerReady && AppController.layerShellSupported) Qt.callLater(updateLayer)

    x: Screen.virtualX + targetX
    y: Screen.virtualY + targetY

    Item {
        id: dotRoot
        anchors.fill: parent
        opacity: ClipboardOverlays.laserActive ? 1.0 : 0.0
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation {
                duration: 160
                easing.type: Easing.OutCubic
            }
        }

        Rectangle {
            anchors.centerIn: parent
            width: 48
            height: 48
            radius: 24
            color: Theme.primary
            opacity: 0.28
        }

        Rectangle {
            anchors.centerIn: parent
            width: 28
            height: 28
            radius: 14
            color: Theme.primary
            opacity: 0.58
        }

        Rectangle {
            anchors.centerIn: parent
            width: 14
            height: 14
            radius: 7
            color: Theme.primary
            border.width: 2
            border.color: "#FFFFFF"
        }
    }
}
