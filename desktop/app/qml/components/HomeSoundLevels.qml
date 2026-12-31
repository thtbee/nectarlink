// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Sound and display's levels in Home's Phone controls: the phone's volumes,
// its brightness and automatic brightness (#1447). What the phone can't
// change is greyed, with why under it.
Column {
    id: levels
    property string deviceId
    property string deviceName
    // What the phone last reported (AppController.phoneToggles), or null.
    property var phoneState: null
    property var volumeFeature: ({})
    // Ring, notification and alarm volume.
    property var volumesFeature: ({})
    property var dndFeature: ({})
    property var brightnessFeature: ({})
    property var autoBrightnessFeature: ({})

    function has(name) {
        return phoneState !== null && phoneState[name] !== undefined && phoneState[name] !== null
    }
    function level(name) {
        return has(name) ? phoneState[name] : 0
    }

    readonly property bool volumesCan: volumesFeature.state === "available"
    readonly property string ringer: phoneState ? phoneState.ringer : "ring"
    // Android lets nobody leave silent without Do Not Disturb access.
    readonly property bool ringHeld: volumesCan && ringer === "silent" && dndFeature.state !== "available"
    readonly property bool autoCan: autoBrightnessFeature.state === "available"
    // The phone could change it, but has none.
    readonly property bool noAuto: autoCan && !has("auto_brightness")

    spacing: 12
    Glides {}

    HomeToggleSlider {
        objectName: "volume"
        width: parent.width
        deviceId: levels.deviceId
        toggleId: "volume"
        title: qsTranslate("HomePage", "Volume")
        iconPath: shownValue === 0 ? Icons.soundOff : Icons.speaker
        phoneValue: levels.level("volume")
        feature: levels.volumeFeature
    }

    HomeToggleSlider {
        objectName: "ringVolume"
        width: parent.width
        deviceId: levels.deviceId
        toggleId: "ring_volume"
        title: qsTranslate("HomePage", "Ring volume")
        iconPath: Icons.ring
        known: levels.has("ring_volume")
        tolerance: 10
        phoneValue: levels.level("ring_volume")
        feature: levels.ringHeld ? levels.dndFeature : levels.volumesFeature
        // Why all three can't be changed is said once, under the last.
        showLock: levels.ringHeld
    }

    HomeToggleSlider {
        objectName: "notificationVolume"
        width: parent.width
        deviceId: levels.deviceId
        toggleId: "notification_volume"
        title: qsTranslate("HomePage", "Notification volume")
        iconPath: Icons.bell
        known: levels.has("notification_volume")
        tolerance: 10
        phoneValue: levels.level("notification_volume")
        // Android keeps notifications quiet while the ringer is.
        feature: levels.volumesCan && levels.ringer !== "ring" ? ({ state: "waiting" }) : levels.volumesFeature
        showLock: false
        note: levels.volumesCan && levels.ringer !== "ring"
              ? qsTranslate("HomePage", "Choose Ring to change this.") : ""
    }

    HomeToggleSlider {
        objectName: "alarmVolume"
        width: parent.width
        deviceId: levels.deviceId
        toggleId: "alarm_volume"
        title: qsTranslate("HomePage", "Alarm volume")
        iconPath: Icons.alarm
        known: levels.has("alarm_volume")
        tolerance: 10
        phoneValue: levels.level("alarm_volume")
        feature: levels.volumesFeature
    }

    HomeToggleSlider {
        objectName: "brightness"
        width: parent.width
        deviceId: levels.deviceId
        toggleId: "brightness"
        title: qsTranslate("HomePage", "Brightness")
        iconPath: Icons.brightness
        phoneValue: levels.level("brightness")
        feature: levels.brightnessFeature
    }

    Column {
        width: parent.width
        spacing: 4

        Item {
            width: parent.width
            height: Math.max(autoSwitch.height, autoLabel.implicitHeight)
            Txt {
                id: autoLabel
                anchors.left: parent.left
                anchors.right: autoSwitch.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                role: "bodySmall"
                muted: !autoSwitch.enabled
                wrapMode: Text.WordWrap
                text: qsTranslate("HomePage", "Automatic brightness")
            }
            Toggle {
                id: autoSwitch
                objectName: "autoBrightness"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                enabled: levels.autoCan && !levels.noAuto
                label: qsTranslate("HomePage", "Automatic brightness")
                checked: levels.has("auto_brightness") && levels.phoneState.auto_brightness === true
                onToggled: (on) => AppController.setPhoneToggle(levels.deviceId, "auto_brightness", String(on))
            }
            // The phone said no: the toast says why, the switch goes back.
            Connections {
                target: AppController
                function onPhoneToggleFailed(device, id) {
                    if (device === levels.deviceId && id === "auto_brightness")
                        autoSwitch.reject("")
                }
            }
        }
        Txt {
            objectName: "noAuto"
            width: parent.width
            visible: levels.noAuto
            role: "caption"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTranslate("HomePage", "%1 has no automatic brightness.").arg(levels.deviceName)
        }
        LockChip {
            objectName: "autoLock"
            anchors.left: parent.left
            // Without the permission, the brightness above says so already.
            visible: !levels.autoCan && label.length > 0 && levels.brightnessFeature.state === "available"
                     && levels.autoBrightnessFeature.action !== "enableToggle"
            feature: levels.autoBrightnessFeature
            maxWidth: parent.width
        }
    }
}
