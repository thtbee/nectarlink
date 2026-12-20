// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Debounced 0..=100 slider for a phone setting (media volume, screen brightness).
Column {
    id: slider
    property string deviceId
    property string toggleId
    property string title
    property string iconPath
    property int phoneValue: 0
    property var feature: ({})
    readonly property bool available: feature.state === "available"
    property int dragValue: -1
    readonly property int shownValue: dragValue >= 0 ? dragValue : Math.max(0, Math.min(100, phoneValue))

    spacing: 4

    Timer {
        id: sendDebounce
        interval: 100
        onTriggered: if (slider.dragValue >= 0) {
            AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(slider.dragValue))
        }
    }
    Timer {
        id: settle
        interval: 400
        onTriggered: if (!dragArea.pressed) slider.dragValue = -1
    }

    Item {
        width: parent.width
        height: 20
        Row {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            spacing: 6
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                size: 18
                name: slider.iconPath
                color: slider.available ? Theme.surfaceContent : Theme.surfaceContentVariant
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "bodySmall"
                muted: !slider.available
                text: slider.title
            }
        }
        Txt {
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            role: "caption"
            muted: true
            text: qsTranslate("HomePage", "%1%").arg(slider.shownValue)
        }
    }

    FocusScope {
        id: barScope
        width: parent.width
        height: 18
        activeFocusOnTab: slider.available
        Accessible.role: Accessible.Slider
        Accessible.name: slider.title
        Accessible.description: qsTranslate("HomePage", "%1%").arg(slider.shownValue)
        Accessible.onPressAction: if (slider.available) {
            const next = slider.shownValue >= 80 ? 25 : slider.shownValue + 20
            slider.dragValue = next
            settle.restart()
            AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(next))
        }
        Keys.onPressed: (event) => {
            if (!slider.available) return
            if (event.key === Qt.Key_Left || event.key === Qt.Key_Down) {
                const next = Math.max(0, slider.shownValue - 5)
                slider.dragValue = next
                settle.restart()
                AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(next))
                event.accepted = true
            } else if (event.key === Qt.Key_Right || event.key === Qt.Key_Up) {
                const next = Math.min(100, slider.shownValue + 5)
                slider.dragValue = next
                settle.restart()
                AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(next))
                event.accepted = true
            }
        }

        readonly property real fraction: slider.shownValue / 100.0

        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            radius: 6
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(barScope)
        }

        Rectangle {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            height: 6
            radius: 3
            color: Theme.surfaceContainerHighest
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            opacity: slider.available ? 1 : 0.45

            Rectangle {
                id: sliderFill
                width: parent.width * barScope.fraction
                height: parent.height
                radius: parent.radius
                color: slider.available
                       ? (Theme.graphite ? Theme.surfaceContent : Theme.primary)
                       : Theme.surfaceContentVariant
                Behavior on width {
                    enabled: !Theme.reduceMotion && !dragArea.pressed
                    NumberAnimation { duration: 120; easing.type: Easing.OutCubic }
                }
            }
        }

        Rectangle {
            visible: slider.available
            x: Math.max(0, Math.min(barScope.width - width, sliderFill.width - width / 2))
            anchors.verticalCenter: parent.verticalCenter
            width: 14; height: 14; radius: 7
            color: Theme.graphite ? Theme.surfaceContent : Theme.primary
            border.width: Theme.focusVisible(barScope) ? 2 : 0
            border.color: Theme.surface
            scale: dragArea.pressed ? 1.15 : 1.0
            Behavior on scale {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 150; easing.type: Easing.OutCubic }
            }
        }

        MouseArea {
            id: dragArea
            anchors.fill: parent
            anchors.margins: -4
            enabled: slider.available
            hoverEnabled: true
            cursorShape: slider.available ? Qt.PointingHandCursor : Qt.ArrowCursor
            function levelAt(x) {
                return Math.round(Math.max(0, Math.min(1, (x - 4) / barScope.width)) * 100)
            }
            onPressed: (mouse) => {
                settle.stop()
                slider.dragValue = levelAt(mouse.x)
                if (!sendDebounce.running) sendDebounce.start()
            }
            onPositionChanged: (mouse) => {
                if (pressed) {
                    slider.dragValue = levelAt(mouse.x)
                    if (!sendDebounce.running) sendDebounce.start()
                }
            }
            onReleased: (mouse) => {
                sendDebounce.stop()
                const finalVal = levelAt(mouse.x)
                slider.dragValue = finalVal
                AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(finalVal))
                settle.restart()
            }
            onCanceled: {
                sendDebounce.stop()
                slider.dragValue = -1
            }
        }
    }

    LockChip {
        visible: !slider.available && label.length > 0 && slider.feature.action !== "enableToggle"
        feature: slider.feature
        maxWidth: parent.width
    }
}
