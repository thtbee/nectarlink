// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// With a window or a video file as the webcam, its card is on every phone's
// Home: the picture goes on when Home goes from one phone to another.
Item {
    id: root
    width: 1100
    // Tall enough for every card: one out of sight asks for no picture.
    height: 3000

    Component {
        id: pageComponent
        HomePage {
            width: root.width
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "HomeWebcamPicture"
        when: windowShown

        function addPhone(id) {
            DeviceList.append({
                deviceId: id, name: id, rawName: id, hasNickname: false,
                kind: "phone", os: "android", osVersion: "15", model: "Pixel 9", online: true,
                path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            })
            DeviceList.revision += 1
        }

        function init() {
            Webcam.reset()
            Webcam.homePreview = false
            Webcam.activeSource = "pc_window"
            Webcam.phase = "streaming"
            DeviceList.clear()
            Preferences.resetHomeStub()
            const layout = JSON.parse(JSON.stringify(Preferences.homeCatalogData.default))
            layout.cards.unshift({ id: "webcam", lane: 0, size: "m", wide: true, x: 0, w: 12 })
            for (const id of ["phone-1", "phone-2"]) {
                Preferences.homePut(id, layout)
                addPhone(id)
            }
            Preferences.homeChanged()
        }

        function cleanup() {
            Webcam.reset()
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.resetHomeStub()
            AppController.currentDevice = 0
        }

        function test_the_picture_goes_on_from_phone_to_phone_data() {
            // Up the list the new card asks before the old one lets go.
            return [{ tag: "up", from: 1, to: 0 }, { tag: "down", from: 0, to: 1 }]
        }

        function test_the_picture_goes_on_from_phone_to_phone(data) {
            const ids = ["phone-1", "phone-2"]
            AppController.currentDevice = data.from
            const page = createTemporaryObject(pageComponent, root)
            verify(page)
            tryCompare(page, "currentDeviceId", ids[data.from])
            tryVerify(() => Webcam.homePreview, 2000, "the card asks for the picture")

            AppController.currentDevice = data.to
            tryCompare(page, "currentDeviceId", ids[data.to])
            wait(300)
            verify(Webcam.homePreview, "the picture goes on")

            page.visible = false
            tryVerify(() => !Webcam.homePreview, 1000, "nobody sees it")
            page.visible = true
            tryVerify(() => Webcam.homePreview)
            Webcam.phase = "idle"
            tryVerify(() => !Webcam.homePreview, 1000, "off with the webcam")
        }

        function test_the_picture_goes_off_with_the_page() {
            const page = pageComponent.createObject(root)
            tryVerify(() => Webcam.homePreview, 2000)
            page.destroy()
            tryVerify(() => !Webcam.homePreview, 1000)
        }
    }
}
