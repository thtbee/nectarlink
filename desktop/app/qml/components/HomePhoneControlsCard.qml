// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Home's quick settings card: the phone's toggles and this PC's, and Sound &
// display (ringer, volumes, brightness).
HomeCardFrame {
    id: phoneControls
    required property Item home
    required property HomeLayoutController arrange
    required property Item page

    readonly property var chosen: arrange.itemsOf("phoneControls").filter(i => !arrange.itemAbsent(i))
    function shows(item) { return chosen.indexOf(item) >= 0 }
    readonly property bool connected: home.online && state !== null
    readonly property bool expanded: sections.soundShown
    PhoneControlsSections {
        id: sections
        size: phoneControls.size
        connected: phoneControls.connected
    }
    headerActions: [
        Button {
            anchors.verticalCenter: parent.verticalCenter
            visible: phoneControls.connected && !Iphone.out(phoneControls.volumeFeature)
            variant: "text"
            size: "sm"
            text: sections.soundOpen ? qsTranslate("HomePage", "Less") : qsTranslate("HomePage", "Sound and display")
            onClicked: sections.toggleSound()
        }
    ]
    property bool confirmWifiOff: false
    property bool hotspotActive: false
    property var hoveredLockedFeature: null
    // The phone doesn't report its hotspot, so this is only ever what was asked.
    Connections {
        target: AppController
        function onPhoneToggleFailed(device, id) {
            if (device === home.deviceId && id === "hotspot")
                phoneControls.hotspotActive = !phoneControls.hotspotActive
        }
    }
    readonly property var state: {
        if (AppController.phoneTogglesRevision < 0)
            return null
        const raw = AppController.phoneToggles(home.deviceId)
        if (!raw || raw.length === 0)
            return null
        try {
            return JSON.parse(raw)
        } catch (e) {
            return null
        }
    }
    readonly property bool hasFlashlight: state !== null
        && state.flashlight !== undefined && state.flashlight !== null
    readonly property var dndFeature: home.feature("toggles.dnd")
    readonly property var flashlightFeature: home.feature("toggles.flashlight")
    readonly property var ringerFeature: home.feature("toggles.ringer")
    readonly property var volumeFeature: home.feature("toggles.volume")
    readonly property var volumesFeature: home.feature("toggles.volumes")
    readonly property var brightnessFeature: home.feature("toggles.brightness")
    readonly property var autoBrightnessFeature: home.feature("toggles.auto_brightness")
    readonly property var wifiFeature: home.feature("toggles.wifi")
    readonly property var bluetoothFeature: home.feature("toggles.bluetooth")
    readonly property var locationFeature: home.feature("toggles.location")
    // Only phones that can switch it, with Elevated on, show it (#746).
    readonly property bool hasLocation: state !== null
        && state.location !== undefined && state.location !== null
        && locationFeature.state === "available"
    readonly property var webcamFeature: home.feature("camera.webcam")
    readonly property var activeLockFeature: {
        if (hoveredLockedFeature && hoveredLockedFeature.state === "locked")
            return hoveredLockedFeature
        return ({})
    }
    onVisibleChanged: if (!visible) confirmWifiOff = false

    MediaHandoffToggles {
        id: mediaHandoff
        deviceId: home.deviceId
        deviceName: home.name
        online: home.online
        soundFeatureState: home.feature("mirroring.sound").state || ""
        micFeature: home.feature("media.phone_mic")
    }

    Shortcut {
        sequence: "Esc"
        enabled: page.active && !page.editing && phoneControls.confirmWifiOff
            && !page.homeOverlayOpen && !ModalStack.top(page.Window.window)
        onActivated: phoneControls.confirmWifiOff = false
    }

    function toggleIcon(t) {
        if (mediaHandoff.owns(t))
            return mediaHandoff.icon(t)
        return t === "dnd" ? Icons.moon : t === "torch" ? Icons.flashlight : t === "wifi" ? Icons.wifi
            : t === "bt" ? Icons.bluetooth : t === "loc" ? Icons.location : Icons.globe
    }
    function toggleShortTitle(t) {
        if (mediaHandoff.owns(t))
            return mediaHandoff.shortTitle(t)
        return t === "dnd" ? qsTranslate("HomePage", "DND") : t === "torch" ? qsTranslate("HomePage", "Torch") : t === "wifi" ? qsTranslate("HomePage", "Wi‑Fi")
            : t === "bt" ? qsTranslate("HomePage", "BT") : t === "loc" ? qsTranslate("HomePage", "Location") : qsTranslate("HomePage", "Hotspot")
    }
    function toggleLabel(t) {
        if (mediaHandoff.owns(t))
            return mediaHandoff.label(t)
        return t === "dnd" ? qsTranslate("HomePage", "Do Not Disturb") : t === "torch" ? qsTranslate("HomePage", "Flashlight") : t === "wifi" ? qsTranslate("HomePage", "Wi‑Fi")
            : t === "bt" ? qsTranslate("HomePage", "Bluetooth") : t === "loc" ? qsTranslate("HomePage", "Location") : qsTranslate("HomePage", "Instant Hotspot")
    }
    function toggleOn(t) {
        if (mediaHandoff.owns(t))
            return mediaHandoff.on(t)
        if (t === "hotspot")
            return hotspotActive
        if (state === null)
            return false
        return t === "dnd" ? Boolean(state.dnd) : t === "torch" ? state.flashlight === true
            : t === "wifi" ? Boolean(state.wifi) : t === "bt" ? Boolean(state.bluetooth) : state.location === true
    }
    function toggleFeature(t) {
        if (mediaHandoff.owns(t))
            return ({ state: "available" })
        return t === "dnd" ? dndFeature : t === "torch" ? flashlightFeature : t === "bt" ? bluetoothFeature
            : t === "loc" ? locationFeature : wifiFeature
    }
    function runToggle(t, on) {
        if (mediaHandoff.owns(t)) {
            mediaHandoff.set(t, !on)
        } else if (t === "wifi") {
            if (on)
                confirmWifiOff = true
            else
                AppController.setPhoneToggle(home.deviceId, "wifi", "true")
        } else if (t === "hotspot") {
            hotspotActive = !hotspotActive
            AppController.setPhoneToggle(home.deviceId, "hotspot", String(hotspotActive))
        } else {
            const name = t === "dnd" ? "dnd" : t === "torch" ? "flashlight" : t === "bt" ? "bluetooth" : "location"
            AppController.setPhoneToggle(home.deviceId, name, String(!on))
        }
    }

    Column {
        width: parent.width
        spacing: 12
        Glides {}

        // Offline, the phone's toggles' place says so, and nothing jumps when it connects.
        Item {
            width: parent.width
            height: 52
            visible: !phoneControls.connected
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTranslate("HomePage", "When connected")
            }
        }

        // The toggles chosen, in the order chosen, all the same
        // size on one grid at every size: the phone's while it's
        // connected (the ones it can't switch are left out), and
        // this PC's. When they don't fit in one row they fold
        // evenly (8 that fit 5 a row make two rows of 4).
        QuickActionStrip {
            id: toggleRow
            width: parent.width
            minTileWidth: Math.round(60 * Math.max(1, Theme.textScale))
            readonly property var toggles: sections.toggles(phoneControls.chosen, mediaHandoff,
                t => ["dnd", "torch", "wifi", "bt", "loc", "hotspot"].indexOf(t) >= 0
                  && (t !== "torch" || phoneControls.hasFlashlight)
                  && (t !== "loc" || phoneControls.hasLocation))
            visible: toggles.length > 0
            model: toggles
            delegate: QuickToggleButton {
                id: quickToggle
                required property string modelData
                // The id the phone's answer comes back with.
                readonly property string phoneId: modelData === "torch" ? "flashlight"
                    : modelData === "bt" ? "bluetooth" : modelData === "loc" ? "location" : modelData
                width: toggleRow.tileWidth
                height: toggleRow.tileHeight
                iconPath: phoneControls.toggleIcon(modelData)
                shortTitle: phoneControls.toggleShortTitle(modelData)
                label: phoneControls.toggleLabel(modelData)
                active: phoneControls.toggleOn(modelData)
                feature: phoneControls.toggleFeature(modelData)
                reason: mediaHandoff.reason(modelData)
                detail: mediaHandoff.detail(modelData)
                // Turning Wi-Fi off asks first: it lights only once confirmed.
                optimistic: modelData !== "wifi" || !shownActive
                onLockedClicked: phoneControls.hoveredLockedFeature = (phoneControls.hoveredLockedFeature === feature ? ({}) : feature)
                // What it showed before the press, as runToggle expects.
                onClicked: (wasActive) => phoneControls.runToggle(modelData, wasActive)
                // The phone said no: the toast says why, the toggle goes back.
                Connections {
                    target: AppController
                    function onPhoneToggleFailed(device, id) {
                        if (device === home.deviceId && id === quickToggle.phoneId)
                            quickToggle.reject("")
                    }
                }
                // The same for the microphone, when the phone said Not now.
                Connections {
                    target: PhoneMic
                    enabled: quickToggle.modelData === "phoneMic"
                    function onPhaseChanged() {
                        if (PhoneMic.phase === "off")
                            quickToggle.reject("")
                    }
                }
            }
        }

        // A prompt waiting on the phone, such as Play on phone's
        // notification, stays in sight. So does why the connected phone's
        // microphone can't be used.
        Txt {
            width: parent.width
            visible: text.length > 0
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: mediaHandoff.prompt.length > 0 ? mediaHandoff.prompt
                : home.online && phoneControls.shows("phoneMic") ? mediaHandoff.micReason : ""
        }

        // How loud it plays here, apart from the PC's own volume (#577).
        // The phone's volume keys move it too.
        Column {
            id: phoneSoundVolume
            readonly property int level: MediaList.revision >= 0 ? MediaList.phoneSoundVolume() : 100
            width: parent.width
            spacing: 4
            visible: sections.extrasShown && phoneControls.shows("phoneSound")
                     && (MediaList.revision >= 0 ? MediaList.phoneSoundState(home.deviceId) : "off") === "playing"

            Timer {
                id: phoneSoundVolumeSave
                interval: 600
                property int pending: 0
                onTriggered: MediaList.setPhoneSoundVolume(pending, true)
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
                        name: phoneSoundVolume.level === 0 ? Icons.soundOff : Icons.speaker
                        color: Theme.surfaceContent
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        text: qsTranslate("HomePage", "Phone sound volume")
                    }
                }
                Txt {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    role: "caption"
                    muted: true
                    text: qsTranslate("HomePage", "%1%").arg(phoneSoundVolume.level)
                }
            }

            ValueSlider {
                width: parent.width
                value: phoneSoundVolume.level
                label: qsTranslate("HomePage", "Phone sound volume")
                valueText: qsTranslate("HomePage", "%1%").arg(phoneSoundVolume.level)
                onMoved: (next) => {
                    MediaList.setPhoneSoundVolume(next, false)
                    phoneSoundVolumeSave.pending = next
                    phoneSoundVolumeSave.restart()
                }
            }
        }

        LockChip {
            visible: label.length > 0
            feature: phoneControls.activeLockFeature
            maxWidth: parent.width
        }

        // Confirm before turning Wi-Fi off, since that can sever the link.
        Rectangle {
            width: parent.width
            height: wifiConfirmCol.height + 20
            visible: phoneControls.confirmWifiOff && phoneControls.state !== null && Boolean(phoneControls.state.wifi)
            radius: Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
            border.width: 1
            border.color: Theme.outlineVariant
            Column {
                id: wifiConfirmCol
                anchors.left: parent.left
                anchors.leftMargin: 12
                y: 10
                width: parent.width - 24
                spacing: 8
                Txt {
                    width: parent.width
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    text: qsTranslate("HomePage", "Turning off Wi‑Fi may disconnect %1.")
                          .arg(home.name)
                }
                Row {
                    anchors.right: parent.right
                    spacing: 8
                    Button {
                        variant: "text"
                        size: "sm"
                        text: qsTranslate("HomePage", "Cancel")
                        onClicked: phoneControls.confirmWifiOff = false
                    }
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("HomePage", "Turn off")
                        onClicked: {
                            phoneControls.confirmWifiOff = false
                            AppController.setPhoneToggle(home.deviceId, "wifi", "false")
                        }
                    }
                }
            }
        }

        Column {
            width: parent.width
            spacing: 12
            visible: phoneControls.expanded && phoneControls.connected

            // Ringer mode segmented control.
            Column {
                width: parent.width
                spacing: 6
                Segmented {
                    width: parent.width
                    enabled: phoneControls.ringerFeature.state === "available"
                             || phoneControls.ringerFeature.state === "partial"
                    opacity: enabled ? 1 : 0.5
                    options: [
                        { value: "ring", label: qsTranslate("HomePage", "Ring") },
                        { value: "vibrate", label: qsTranslate("HomePage", "Vibrate") },
                        { value: "silent", label: qsTranslate("HomePage", "Silent") }
                    ]
                    value: phoneControls.state ? phoneControls.state.ringer : "ring"
                    onPicked: (mode) => AppController.setPhoneToggle(home.deviceId, "ringer", mode)
                }
                LockChip {
                    anchors.left: parent.left
                    visible: phoneControls.ringerFeature.state === "locked" && label.length > 0
                    feature: phoneControls.ringerFeature
                    maxWidth: parent.width
                }
            }

            // The volumes and brightness.
            HomeSoundLevels {
                width: parent.width
                deviceId: home.deviceId
                deviceName: home.name
                phoneState: phoneControls.state
                volumeFeature: phoneControls.volumeFeature
                volumesFeature: phoneControls.volumesFeature
                dndFeature: phoneControls.dndFeature
                brightnessFeature: phoneControls.brightnessFeature
                autoBrightnessFeature: phoneControls.autoBrightnessFeature
            }
        }
    }
}
