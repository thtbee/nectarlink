// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Debounced 0..=100 slider for a phone setting (a volume, screen brightness).
Column {
    id: slider
    property string deviceId
    property string toggleId
    property string title
    property string iconPath
    property int phoneValue: 0
    property var feature: ({})
    // Whether the phone reports it: without, no number shows.
    property bool known: true
    // Whether what unlocks it shows under it.
    property bool showLock: true
    // Why it can't be changed right now, when nothing needs unlocking.
    property string note: ""
    // How far the phone's nearest step may be from what was asked.
    property real tolerance: 7
    readonly property bool available: feature.state === "available"
    readonly property HeldValue level: HeldValue {
        actual: Math.max(0, Math.min(100, slider.phoneValue))
        tolerance: slider.tolerance
    }
    readonly property int shownValue: Math.round(level.shown)
    function set(value) {
        const next = Math.max(0, Math.min(100, value))
        level.set(next)
        AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(next))
    }

    spacing: 4

    Timer {
        id: sendDebounce
        interval: 100
        onTriggered: if (slider.level.dragging)
            AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(slider.shownValue))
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
            visible: slider.known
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
        Accessible.description: slider.note.length > 0 ? slider.note
            : slider.known ? qsTranslate("HomePage", "%1%").arg(slider.shownValue) : ""
        Accessible.onIncreaseAction: if (slider.available) slider.set(slider.shownValue + 5)
        Accessible.onDecreaseAction: if (slider.available) slider.set(slider.shownValue - 5)
        Accessible.onPressAction: if (slider.available) slider.set(slider.shownValue >= 80 ? 25 : slider.shownValue + 20)
        Keys.onPressed: (event) => {
            if (!slider.available) return
            if (event.key === Qt.Key_Left || event.key === Qt.Key_Down) {
                slider.set(slider.shownValue - 5)
                event.accepted = true
            } else if (event.key === Qt.Key_Right || event.key === Qt.Key_Up) {
                slider.set(slider.shownValue + 5)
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
            cursorShape: slider.available ? Theme.controlCursor : Qt.ArrowCursor
            function levelAt(x) {
                return Math.round(Math.max(0, Math.min(1, (x - 4) / barScope.width)) * 100)
            }
            onPressed: (mouse) => {
                slider.level.drag(levelAt(mouse.x))
                if (!sendDebounce.running) sendDebounce.start()
            }
            onPositionChanged: (mouse) => {
                if (pressed) {
                    slider.level.drag(levelAt(mouse.x))
                    if (!sendDebounce.running) sendDebounce.start()
                }
            }
            onReleased: (mouse) => {
                sendDebounce.stop()
                slider.set(levelAt(mouse.x))
            }
            onCanceled: {
                sendDebounce.stop()
                slider.level.drop()
            }
        }
    }

    Txt {
        objectName: "note"
        width: parent.width
        visible: slider.note.length > 0
        role: "caption"
        muted: true
        wrapMode: Text.WordWrap
        text: slider.note
    }

    LockChip {
        objectName: "lock"
        anchors.left: parent.left
        visible: slider.showLock && !slider.available && label.length > 0 && slider.feature.action !== "enableToggle"
        feature: slider.feature
        maxWidth: parent.width
    }
}
