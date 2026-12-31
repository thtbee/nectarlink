// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws Home with a phone's cards, and the sidebar's devices, for a person to
// look at: a card whose title has no width gives no warning and fails no test.
// Each look is a PNG in the folder this runs in (scripts/qml-tests.ps1
// -Pictures), which CI keeps as the artifact "home-pictures".
Rectangle {
    id: root
    width: 1280
    height: 820
    color: Theme.surface

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    RailDeviceStack {
        width: Theme.railWidth
        height: 260
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 20
        pinnedIds: ["phone-1", "phone-2", "pc-1"]
    }

    Component {
        id: pageComponent
        HomePage {
            x: Theme.railWidth
            width: root.width - Theme.railWidth
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "Pictures"
        when: windowShown

        function add(changes) {
            const row = {
                deviceId: "phone-1", name: "Pixel 9", rawName: "Pixel 9", hasNickname: false,
                kind: "phone", os: "android", osVersion: "15", model: "Pixel 9", online: true,
                path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3,
                power: "assist", lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            }
            for (const key in changes)
                row[key] = changes[key]
            DeviceList.append(row)
        }

        function initTestCase() {
            Preferences.resetHomeStub()
            DeviceList.clear()
            add({})
            add({ deviceId: "phone-2", name: "Galaxy S26", rawName: "Galaxy S26", battery: 12 })
            add({ deviceId: "pc-1", name: "Desk PC", rawName: "Desk PC", kind: "desktop", os: "windows", online: false, battery: -1 })
            DeviceList.revision += 1
            const features = {}
            for (const id of ["files.send", "files.browse_phone", "clipboard.sync", "notifications", "messages", "calls",
                              "mirror", "webcam", "media", "link.send", "phone.ring", "photos", "remote.type"])
                features[id] = { state: "available" }
            AppController.featureStates = features
            AppController.capsRevision += 1
            AppController.currentDevice = 0
            MediaList.append({
                deviceId: "phone-1", playerId: "player", app: "Music", title: "A song with a rather long title",
                artist: "Artist", art: "", playing: false, canPlay: true, canPause: true, canNext: true,
                canPrevious: true, canSeek: true, volumeSteps: false, duration: 196000, position: 60000, positionAt: 0
            })
            MediaList.revision += 1
        }
        function cleanupTestCase() {
            DeviceList.clear()
            DeviceList.revision += 1
            MediaList.clear()
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.textSize = 100
        }

        function test_home_data() {
            return [
                { tag: "bloom-light", theme: "bloom", mode: "light", size: 100 },
                { tag: "bloom-dark", theme: "bloom", mode: "dark", size: 100 },
                { tag: "graphite-light", theme: "graphite", mode: "light", size: 100 },
                { tag: "bloom-light-125", theme: "bloom", mode: "light", size: 125 }
            ]
        }
        function test_home(data) {
            Preferences.theme = data.theme
            Preferences.colorMode = data.mode
            Preferences.textSize = data.size
            const page = createTemporaryObject(pageComponent, root)
            verify(page)
            tryCompare(page, "currentDeviceId", "phone-1")
            // The cards come in and settle.
            wait(1500)
            let saved = false
            root.grabToImage(result => { saved = result.saveToFile("home-" + data.tag + ".png") })
            tryVerify(() => saved, 5000, "the picture is written")
        }
    }
}
