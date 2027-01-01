// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws Chat asking about pasted files and a pasted picture (#1828) for a person to look
// at, as tst_pictures.qml draws Home: each look is a PNG in the folder this runs in.
Item {
    id: root
    width: 900
    height: 640
    // With an Arabic translation (qmltestrunner -translation) it's laid out from the right.
    LayoutMirroring.enabled: /[\u0600-\u06ff]/.test(qsTranslate("ChatPage", "Send"))
    LayoutMirroring.childrenInherit: true

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    Rectangle {
        id: frame
        anchors.fill: parent
        color: Theme.bloomLight ? Theme.tonedSurface : Theme.graphite ? Theme.surfaceContainerLow : Theme.surface
        ChatPage {
            anchors.fill: parent
            deviceId: "phone-1"
            deviceName: "Pixel 9"
        }
    }

    // A screenshot to paste.
    Rectangle {
        id: screenshot
        width: 640; height: 360
        visible: false
        gradient: Gradient {
            GradientStop { position: 0; color: "#f2b84b" }
            GradientStop { position: 1; color: "#7a5cc8" }
        }
        Rectangle { x: 60; y: 60; width: 520; height: 240; radius: 16; color: "#ffffff" }
    }

    TestCase {
        name: "ChatPastePictures"
        when: windowShown

        // Kept: its URL lasts as long as it does.
        property var grabbed: null
        function initTestCase() {
            screenshot.grabToImage(result => { grabbed = result })
            tryVerify(() => grabbed !== null, 5000)
        }
        function cleanup() {
            ChatModel.pasted = ""
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            wait(300)
        }

        function test_paste_data() {
            const stages = [
                { name: "files", copied: { names: ["Quarterly report.pdf", "Trip to the lake", "notes.txt"], more: 2,
                                           summary: "14 files · 23.4 MB" } },
                { name: "picture", copied: { picture: true, summary: "340 KB" } },
                { name: "away", away: true, copied: { names: ["Quarterly report.pdf"], summary: "1.2 MB" } },
                { name: "too-many", copied: { names: ["Photos"], ready: false, problem: "That's too many files to send at once." } },
                { name: "counting", copied: { names: ["Photos"], ready: false } }
            ]
            const rows = []
            for (const stage of stages)
                for (const theme of ["bloom", "graphite"])
                    for (const mode of ["light", "dark"])
                        rows.push(Object.assign({}, stage, { tag: [stage.name, theme, mode].join("-"), theme: theme, mode: mode }))
            return rows
        }
        function test_paste(data) {
            Preferences.theme = data.theme
            Preferences.colorMode = data.mode
            ChatModel.deviceName = "Pixel 9"
            ChatModel.online = !data.away
            ChatModel.copied = data.name === "picture" ? Object.assign({ preview: grabbed.url.toString() }, data.copied) : data.copied
            ChatModel.offerPaste()
            wait(700)
            let saved = false
            frame.grabToImage(result => { saved = result.saveToFile("paste-" + data.tag + ".png") })
            tryVerify(() => saved, 5000, "the picture is written")
        }
    }
}
