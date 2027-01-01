// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws the two windows for sharing a Wi-Fi network (#1781) for a person to look at, as
// tst_pictures.qml draws Home: each look is a PNG in the folder this runs in.
Item {
    id: root
    width: 640
    height: 560

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    Rectangle {
        id: frame
        anchors.fill: parent
        color: Theme.bloomLight ? Theme.tonedSurface : Theme.graphite ? Theme.surfaceContainerLow : Theme.surface
        WifiOfferSheet { id: question }
        WifiShareSheet { id: sheet }
    }

    TestCase {
        name: "WifiPictures"
        when: windowShown

        function cleanup() {
            WifiShare.offer = "{}"
            WifiShare.share = "{}"
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            tryVerify(() => !question.visible && !sheet.visible)
        }

        readonly property var stages: [
            { name: "offer", offer: { stage: "ask" } },
            { name: "offer-open", offer: { stage: "ask", open: true } },
            { name: "offer-hidden", offer: { stage: "ask", hidden: true } },
            { name: "offer-copy", offer: { stage: "copy" } },
            { name: "share-list", share: { stage: "list", networks: [
                { id: "1", name: "Cafe Lumen", note: "Connected", shareable: true },
                { id: "2", name: "Home", note: "", shareable: true },
                { id: "3", name: "Office-Staff", note: "A work or school network can't be shared.", shareable: false },
                { id: "4", name: "Station", note: "No password", shareable: false }
            ] } },
            { name: "share-confirm", share: { stage: "confirm" } },
            { name: "share-type", share: { stage: "type", problem: "Couldn't read the password. Type it instead." } },
            { name: "share-waiting", share: { stage: "waiting" } },
            { name: "share-ended", share: { stage: "ended", title: "Pixel 9 has Cafe Lumen now", note: "It stays there until someone removes it." } }
        ]

        function test_wifi_data() {
            const looks = [{ tag: "light" }, { tag: "dark", mode: "dark" }]
            const rows = []
            for (const stage of stages)
                for (const look of looks)
                    rows.push(Object.assign({}, stage, { tag: stage.name + "-" + look.tag, mode: look.mode || "light" }))
            rows.push(Object.assign({}, stages[0], { tag: "offer-graphite", theme: "graphite", mode: "light" }))
            rows.push(Object.assign({}, stages.find(s => s.name === "share-list"), { tag: "share-list-graphite", theme: "graphite", mode: "light" }))
            return rows
        }
        function test_wifi(data) {
            Preferences.theme = data.theme || "bloom"
            Preferences.colorMode = data.mode
            if (data.offer)
                WifiShare.offer = JSON.stringify(Object.assign({ id: data.tag, deviceName: "Pixel 9", network: "Cafe Lumen", open: false }, data.offer))
            else
                WifiShare.share = JSON.stringify(Object.assign({ device: "p1", deviceName: "Pixel 9", network: "Cafe Lumen" }, data.share))
            // The buttons that say yes wait a second.
            wait(1300)
            let saved = false
            frame.grabToImage(result => { saved = result.saveToFile("wifi-" + data.tag + ".png") })
            tryVerify(() => saved, 5000, "the picture is written")
        }
    }
}
