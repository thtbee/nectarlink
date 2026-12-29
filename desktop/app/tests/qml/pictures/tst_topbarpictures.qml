// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws the main window as MainWindow puts it together, the rail, the title
// bar and a page, for a person to look at: Home, Notifications and Settings,
// in a usual window and the smallest one, in each theme. The window itself
// needs the app; its backdrop and Hive's comb aren't in these.
Rectangle {
    id: root
    width: 1140
    height: 685
    color: "#808080"

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    NativeWindow {
        id: fake
        currentPage: page === "home" ? home : page === "settings" ? settings : notifications
        currentDeviceName: "Bee's S26 Ultra"
    }

    Rectangle {
        id: shot
        width: root.width
        height: root.height
        color: Theme.surface

        NavRail {
            id: rail
            height: parent.height
            page: fake.page
            notificationsBadge: 1
            messagesBadge: 12
            callsBadge: 7
            currentDeviceName: fake.currentDeviceName
        }
        Rectangle {
            id: pages
            x: Theme.railWidth
            y: Theme.topBarHeight
            width: parent.width - x
            height: parent.height - y
            topLeftRadius: Theme.fluent ? 8 : 18
            clip: true
            color: Theme.fluent ? Theme.layerFill
                : Theme.bloomLight && fake.page !== "home" ? Theme.tonedSurface : Theme.surfaceContainerLow
            HomePage {
                id: home
                anchors.fill: parent
                visible: fake.page === "home"
                active: visible
                externalDeviceBar: true
            }
            NotificationsPage {
                id: notifications
                anchors.fill: parent
                visible: fake.page === "notifications"
                externalDeviceBar: true
            }
            SettingsPage {
                id: settings
                anchors.fill: parent
                visible: fake.page === "settings"
                active: visible
            }
        }
        MainTopBar {
            id: bar
            window: fake
            x: Theme.railWidth
            width: parent.width - x - captionButtons.width
        }
        CaptionButtons {
            id: captionButtons
            window: fake
            anchors.right: parent.right
        }
    }

    TestCase {
        name: "TopBarPictures"
        when: windowShown

        function add(changes) {
            const row = {
                deviceId: "phone-1", name: "Bee's S26 Ultra", rawName: "Bee's S26 Ultra", hasNickname: false,
                kind: "phone", os: "android", osVersion: "17", model: "Galaxy S26 Ultra", online: true,
                path: "lan", rttMs: 6, battery: 87, charging: true, batteryPlugged: "",
                batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3,
                power: "assist", lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            }
            for (const key in changes)
                row[key] = changes[key]
            DeviceList.append(row)
        }
        function addPc(id, name) {
            add({ deviceId: id, name: name, rawName: name, kind: "laptop", os: "windows", model: "" })
        }

        function initTestCase() {
            Preferences.resetHomeStub()
            DeviceList.clear()
            add({})
            addPc("pc-1", "LOQie")
            DeviceList.revision += 1
            const features = {}
            for (const id of ["files.send", "files.browse_phone", "clipboard.sync", "notifications", "messages", "calls",
                              "mirror", "webcam", "media", "link.send", "phone.ring", "photos", "remote.type"])
                features[id] = { state: "available" }
            AppController.featureStates = features
            AppController.capsRevision += 1
            AppController.currentDevice = 0
        }
        function cleanupTestCase() {
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.amoled = false
            Preferences.textSize = 100
            Prompts.pcMirrorActive = false
            Updater.canUpdate = false
            Updater.updateVersion = ""
            Updater.updateBusy = false
        }

        function save(name) {
            // What changed settles; the pages stay built.
            wait(350)
            let saved = false
            shot.grabToImage(result => { saved = result.saveToFile("topbar-" + name + ".png") })
            tryVerify(() => saved, 5000, "the picture is written")
        }

        function test_themes_data() {
            const rows = []
            for (const theme of ["bloom", "graphite", "fluent", "glass", "hive"])
                for (const mode of ["light", "dark"])
                    rows.push({ tag: theme + "-" + mode, theme: theme, mode: mode, black: false })
            rows.push({ tag: "bloom-black", theme: "bloom", mode: "dark", black: true })
            return rows
        }
        function test_themes(data) {
            Preferences.theme = data.theme
            Preferences.colorMode = data.mode
            Preferences.amoled = data.black
            for (const width of [1140, 880]) {
                shot.width = width
                for (const page of ["home", "notifications", "settings"]) {
                    fake.page = page
                    save(page + "-" + width + "-" + data.tag)
                }
            }
        }

        // The tightest it gets: five devices, larger text, this PC's screen shared.
        function test_tight() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.amoled = false
            for (const name of ["Work Phone", "Xiaomi Pad 8 Pro", "Desk PC"])
                addPc(name, name)
            DeviceList.revision += 1
            fake.page = "notifications"
            shot.width = 1140
            save("five-1140")
            shot.width = 880
            save("five-880")
            Preferences.textSize = 125
            Prompts.pcMirrorDeviceName = "Bee's S26 Ultra"
            Prompts.pcMirrorActive = true
            fake.page = "home"
            save("five-880-125-sharing")
            Prompts.pcMirrorActive = false
            Preferences.textSize = 100
            Updater.canUpdate = true
            Updater.updateVersion = "0.1.9"
            save("update-880")
            shot.width = 1140
            save("update-1140")
            Updater.updateProgress = 0.4
            Updater.updateBusy = true
            save("update-loading")
        }
    }
}
