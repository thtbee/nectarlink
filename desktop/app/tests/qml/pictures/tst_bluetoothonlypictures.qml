// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws "Bluetooth only" on a phone's card and the row under Connection it keeps on (#1905)
// for a person to look at, as tst_pictures.qml draws Home: each look is a PNG in the folder
// this runs in.
Item {
    id: root
    width: 1000
    height: 820

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    Rectangle {
        id: frame
        anchors.left: parent.left
        anchors.top: parent.top
        width: 1000
        height: parent.height
        color: Theme.bloomLight ? Theme.tonedSurface : Theme.graphite ? Theme.surfaceContainerLow : Theme.surface
        SettingsPage {
            id: page
            anchors.fill: parent
            anchors.margins: 20
            active: true
        }
    }

    TestCase {
        name: "BluetoothOnlyPictures"
        when: windowShown

        function initTestCase() {
            DeviceList.append({
                deviceId: "phone-1", name: "Pixel 9", rawName: "Pixel 9", hasNickname: false,
                kind: "phone", os: "android", osVersion: "16", model: "Pixel 9", online: true,
                path: "bluetooth", rttMs: 60, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, cellBars: -1, cellType: "", wifiBars: -1, power: "basic",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: false,
                awayControl: false, proximityLevel: "room", proximityRssi: -999
            })
            DeviceList.revision += 1
        }

        function cleanup() {
            Diagnostics.bluetoothOnlyPhones = "{}"
            Diagnostics.bluetoothLinkStatus = ""
            Preferences.bluetoothLink = false
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            frame.width = 1000
        }

        function test_draw_data() {
            const on = { on: true, there: false, possible: true }
            const off = { on: false, there: false, possible: true }
            const not = { on: false, there: false, possible: false }
            return [
                { tag: "on-light", section: "devices", only: on, link: "connected" },
                { tag: "on-dark", section: "devices", only: on, link: "connected", mode: "dark" },
                { tag: "on-graphite", section: "devices", only: on, link: "connected", theme: "graphite" },
                { tag: "on-narrow", section: "devices", only: on, link: "bt_off", width: 560 },
                { tag: "off-light", section: "devices", only: off, link: "ready" },
                { tag: "older-phone-light", section: "devices", only: not, link: "ready" },
                { tag: "on-there-dark", section: "devices", only: { on: false, there: true, possible: true }, link: "waiting", mode: "dark" },
                { tag: "connection-light", section: "connection", only: on, link: "connected" },
                { tag: "connection-dark", section: "connection", only: on, link: "connected", mode: "dark" }
            ]
        }
        function test_draw(data) {
            Preferences.theme = data.theme || "bloom"
            Preferences.colorMode = data.mode || "light"
            Preferences.bluetoothLink = true
            Diagnostics.bluetoothLinkStatus = data.link
            Diagnostics.bluetoothOnlyPhones = JSON.stringify({ "phone-1": data.only })
            frame.width = data.width || 1000
            DeviceList.setProperty(0, "online", data.link === "connected" || data.link === "ready")
            page.openTarget("settings:" + data.section)
            wait(900)
            let saved = false
            frame.grabToImage(result => { saved = result.saveToFile("bluetooth-only-" + data.tag + ".png") })
            tryVerify(() => saved, 5000, "the picture is written")
        }
    }
}
