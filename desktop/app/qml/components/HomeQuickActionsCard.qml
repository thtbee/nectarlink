// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's quick actions: mirror, send, clipboard, find phone, camera and
// webcam, as chosen.
HomeCardFrame {
    id: quickFrame
    required property Item home
    required property HomeLayoutController arrange
    required property AppsSheet appsSheet
    required property HomeClipboardSheet clipboardSheet

    readonly property var chosen: arrange.itemsOf("quickActions").filter(i => !arrange.itemAbsent(i))
    // Large adds the tiles' corner actions as tiles of their own.
    readonly property var shownItems: size !== "l" ? chosen
        : chosen.concat(["openApp", "sendFolder"].filter(i => chosen.indexOf(i) < 0 && !arrange.itemAbsent(i)))
    // As many 150 px tiles as fit, at least two.
    readonly property int tileColumns: Math.max(2, Math.min(shownItems.length,
        Math.floor((width - padding * 2 + 12) / (150 + 12))))
    readonly property bool webcamHere: home.webcamOn

    function tileTitle(item) {
        switch (item) {
        case "mirror": return qsTranslate("HomePage", "Mirror screen")
        case "sendFiles": return qsTranslate("HomePage", "Send files")
        case "sendClipboard": return qsTranslate("HomePage", "Send clipboard")
        case "findPhone": return home.ringing ? qsTranslate("HomePage", "Stop ringing") : qsTranslate("HomePage", "Find phone")
        case "continuity": return qsTranslate("HomePage", "Take photo")
        case "webcam": return qsTranslate("HomePage", "Phone as webcam")
        case "openApp": return qsTranslate("HomePage", "Open an app")
        case "sendFolder": return qsTranslate("HomePage", "Send a folder")
        }
        return ""
    }
    function tileIcon(item) {
        switch (item) {
        case "mirror": return Icons.mirror
        case "sendFiles": return Icons.send
        case "sendClipboard": return Icons.clipboard
        case "findPhone": return Icons.ring
        case "continuity": return Icons.camera
        case "webcam": return Icons.video
        case "openApp": return Icons.apps
        case "sendFolder": return Icons.folder
        }
        return ""
    }
    function tileFeature(item) {
        switch (item) {
        case "mirror": return home.feature("mirroring.view")
        case "sendFiles":
        case "sendFolder": return home.feature("files.send")
        case "sendClipboard": return home.feature("clipboard.pc_to_phone")
        case "findPhone": return home.feature("device.find_phone")
        case "continuity": return home.feature("camera.continuity")
        case "webcam": return home.feature("camera.webcam")
        case "openApp": return home.feature("mirroring.app_windows")
        }
        return ({})
    }
    function tileSubtitle(item) {
        if (item === "continuity")
            return HomeDiscovery.continuityCameraBusy ? HomeDiscovery.continuityCameraStatus : ""
        if (item === "webcam")
            return webcamHere ? (Webcam.statusText.length > 0 ? Webcam.statusText : qsTranslate("HomePage", "Streaming"))
                              : home.webcamSourceLabel(home.webcamNext())
        return ""
    }
    function tileActive(item) {
        switch (item) {
        case "mirror":
            // The phone's screen is showing (its session is 0).
            try {
                return JSON.parse(Mirror.windows).some(w => w.device === home.deviceId && w.session === 0
                                                           && w.phase !== "ended")
            } catch (e) {
                return false
            }
        case "findPhone": return home.ringing
        case "continuity": return HomeDiscovery.continuityCameraBusy
        case "webcam": return webcamHere
        }
        return false
    }
    // The ones that show something running, read out as on or off.
    function tileCheckable(item) {
        return item === "mirror" || item === "findPhone" || item === "continuity" || item === "webcam"
    }
    function queueable(item) {
        return item === "sendFiles" || item === "sendFolder" || item === "sendClipboard" || item === "continuity"
    }
    function sideIcon(item) {
        switch (item) {
        case "mirror": return home.feature("mirroring.app_windows").state === "available" ? Icons.apps : ""
        case "sendFiles": return Icons.folder
        case "sendClipboard": return Preferences.clipboardHistory ? Icons.clipboardList : ""
        case "continuity": return HomeDiscovery.continuityCameraBusy ? Icons.close : Icons.scan
        // What it streams, Open in a window and Settings (#1351).
        case "webcam": return Icons.switchCamera
        }
        return ""
    }
    function sideLabel(item) {
        switch (item) {
        case "mirror": return qsTranslate("HomePage", "Open an app")
        case "sendFiles": return qsTranslate("HomePage", "Send a folder")
        case "sendClipboard": return qsTranslate("HomePage", "Clipboard history")
        case "continuity": return HomeDiscovery.continuityCameraBusy ? qsTranslate("HomePage", "Cancel") : qsTranslate("HomePage", "Scan document")
        case "webcam": return qsTranslate("HomePage", "Webcam source")
        }
        return ""
    }
    // Whether it can be pressed: what ActionTile.available says.
    function tileAvailable(item) {
        const f = tileFeature(item)
        return f.state === "available" || f.state === "partial"
            || (item === "webcam" && f.state === "locked" && f.action === "enableAddon")
            || (queueable(item) && (!home.online || f.state === "unknown")
                && f.state !== "locked" && f.state !== "unsupported")
    }
    function run(item) {
        switch (item) {
        case "mirror": Mirror.start(home.deviceId); break
        case "sendFiles": home.pickFiles(); break
        case "sendFolder": home.pickFolder(); break
        case "sendClipboard": ClipboardOverlays.sendClipboard(home.deviceId); break
        case "findPhone": Prompts.ring(home.deviceId, !home.ringing); break
        case "continuity": HomeDiscovery.startContinuityCamera("photo"); break
        case "webcam":
            if (webcamHere)
                Webcam.stop()
            else
                home.startWebcam()
            break
        case "openApp": appsSheet.openFor(home.deviceId, home.name); break
        }
    }
    // `tile`: the tile whose corner was clicked, for a menu under it.
    function runSide(item, tile) {
        switch (item) {
        case "mirror": appsSheet.openFor(home.deviceId, home.name); break
        case "sendFiles": home.pickFolder(); break
        case "sendClipboard":
            clipboardSheet.clipboardSearch.text = ""
            clipboardSheet.open()
            break
        case "continuity":
            if (HomeDiscovery.continuityCameraBusy)
                HomeDiscovery.cancelContinuityCamera()
            else
                HomeDiscovery.startContinuityCamera("scan")
            break
        case "webcam":
            home.openWebcamMenu(tile.sideButton, 0, tile.sideButton.height + 4, true,
                                Theme.focusVisible(tile.sideButton))
            break
        }
    }

    Column {
        width: parent.width

        Grid {
            id: quickTiles
            width: parent.width
            visible: quickFrame.size !== "s"
            columns: quickFrame.tileColumns
            spacing: 12
            readonly property real tileWidth: (width - spacing * (columns - 1)) / columns
            // Every tile as tall as the tallest, so a row lines up.
            readonly property real tileHeight: {
                let tallest = 0
                for (let i = 0; i < tileRepeater.count; i++) {
                    const tile = tileRepeater.itemAt(i)
                    if (tile)
                        tallest = Math.max(tallest, tile.naturalHeight)
                }
                return tallest
            }
            Repeater {
                id: tileRepeater
                model: quickFrame.size !== "s" ? quickFrame.shownItems : []
                delegate: HomeActionTile {
                    id: quickTile
                    required property string modelData
                    width: quickTiles.tileWidth
                    height: quickTiles.tileHeight
                    deviceOnline: home.online
                    queueableWhenOffline: quickFrame.queueable(modelData)
                    playableWhenAddonMissing: modelData === "webcam"
                    accented: modelData === "continuity"
                    title: quickFrame.tileTitle(modelData)
                    subtitle: quickFrame.tileSubtitle(modelData)
                    iconPath: quickFrame.tileIcon(modelData)
                    feature: quickFrame.tileFeature(modelData)
                    active: quickFrame.tileActive(modelData)
                    sideIcon: quickFrame.sideIcon(modelData)
                    sideLabel: quickFrame.sideLabel(modelData)
                    sideAlwaysAvailable: modelData === "sendClipboard"
                    onClicked: quickFrame.run(modelData)
                    onSideClicked: quickFrame.runSide(modelData, quickTile)
                }
            }
        }

        // Small: one row of icons with their names under them,
        // like the phone's toggles (#1084); it folds onto a
        // second row when the card is too narrow for them all.
        QuickActionStrip {
            id: quickStrip
            width: parent.width
            visible: quickFrame.size === "s"
            model: quickFrame.size === "s" ? quickFrame.shownItems : []
            delegate: QuickActionTile {
                required property string modelData
                width: quickStrip.tileWidth
                height: quickStrip.tileHeight
                iconPath: quickFrame.tileIcon(modelData)
                label: quickFrame.tileTitle(modelData)
                subtitle: quickFrame.tileSubtitle(modelData)
                active: quickFrame.tileActive(modelData)
                checkable: quickFrame.tileCheckable(modelData)
                available: quickFrame.tileAvailable(modelData)
                feature: quickFrame.tileFeature(modelData)
                onClicked: quickFrame.run(modelData)
            }
        }
    }
}
