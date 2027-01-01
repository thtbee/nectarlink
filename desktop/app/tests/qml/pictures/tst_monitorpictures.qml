// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws another PC's window as a monitor in each of its states, for a person to look at,
// as tst_pictures.qml draws Home: each look is a PNG in the folder this runs in. The
// language is the one the runner is given with -translation; Arabic is laid out from the right.
Item {
    id: root
    width: 200
    height: 200

    readonly property string language: qsTranslate("PcScreenWindow", "Use as a monitor")
    readonly property string suffix: /[\u0600-\u06ff]/.test(language) ? "-ar" : language === "Use as a monitor" ? "" : "-de"

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    Component {
        id: windowComponent
        PcScreenWindow { mirrorKey: "pc/0" }
    }
    Component {
        id: promptComponent
        Window {
            visible: true
            width: 900
            height: 620
            color: Theme.surface
            LayoutMirroring.enabled: root.suffix === "-ar"
            LayoutMirroring.childrenInherit: true
            MainPcMirrorPromptSheet { anchors.fill: parent }
        }
    }
    // Stands for the other PC's desktop.
    Component {
        id: desktopComponent
        Rectangle {
            gradient: Gradient {
                GradientStop { position: 0; color: "#3d5a80" }
                GradientStop { position: 1; color: "#98c1d9" }
            }
            Rectangle {
                x: parent.width * 0.12; y: parent.height * 0.14
                width: parent.width * 0.5; height: parent.height * 0.6
                radius: 8
                color: "#f7f7f7"
            }
            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width; height: 44
                color: "#20262e"
            }
        }
    }

    TestCase {
        name: "MonitorPictures"
        when: windowShown

        property string before: ""
        function initTestCase() { before = Mirror.windows }
        function cleanup() {
            Mirror.windows = before
            Prompts.pcMirrorPromptDeviceId = ""
            Prompts.pcMirrorPromptMonitor = false
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
        }

        readonly property var screens: [
            { id: 1, shown: false, number: 1, name: "DELL U2723QE" }, { id: 2, shown: false, number: 2, name: "DELL U2723QE" },
            { id: 4, shown: true, number: 4, name: "VDD by MTT" }
        ]
        function say(info, pc) {
            Mirror.windows = JSON.stringify([Object.assign({
                key: "pc/0", monitorScreen: "", device: "pc", session: 0, name: "Studio", phase: "showing", online: true,
                app: false, savedX: null, savedY: null, savedWidth: 0, savedHeight: 0,
                pc: Object.assign({ why: "", away: "", sound: false, screens: screens, monitor: true, returning: false,
                                    copyHint: false }, pc)
            }, info)])
        }
        function write(item, name) {
            let saved = false
            item.grabToImage(result => { saved = result.saveToFile("monitor-" + name + root.suffix + ".png") })
            tryVerify(() => saved, 5000, "the picture is written")
        }

        function test_states_data() {
            const states = [
                { tag: "asking", info: { phase: "asking" }, pc: {} },
                { tag: "window", info: {}, pc: { monitor: false }, windowed: true, picture: true },
                { tag: "menu", info: {}, pc: { monitor: false }, windowed: true, picture: true, menu: true },
                { tag: "showing", info: {}, pc: {}, picture: true },
                { tag: "bar", info: {}, pc: {}, picture: true, bar: true },
                { tag: "reconnecting", info: { phase: "asking" }, pc: { returning: true }, had: true },
                { tag: "missing", info: { phase: "asking" }, had: true, pc: { returning: true, missing: true,
                    screens: [{ id: 1, shown: false, number: 1, name: "DELL U2723QE" }, { id: 2, shown: false, number: 2, name: "" }] } },
                { tag: "ask-again", info: { phase: "ended" }, pc: { why: "ask_again" }, had: true },
                { tag: "stopped", info: { phase: "ended" }, pc: {}, had: true },
                { tag: "locked", info: {}, pc: { away: "locked" }, picture: true },
                { tag: "no-virtual-monitor", info: {}, pc: { copyHint: true }, picture: true },
                { tag: "no-virtual-monitor-window", info: {}, pc: { copyHint: true }, picture: true, windowed: true, left: true }
            ]
            const all = []
            for (const mode of ["light", "dark"])
                for (const state of states)
                    all.push(Object.assign({}, state, { tag: state.tag + "-" + mode, mode: mode }))
            return all
        }
        function test_states(data) {
            Preferences.colorMode = data.mode
            say({ phase: "asking" }, data.had || data.picture ? { monitor: data.pc.monitor !== false } : data.pc)
            const win = createTemporaryObject(windowComponent, root)
            verify(win)
            const video = findChild(win.contentItem, "pcScreenVideo")
            if (!data.picture && !data.had)
                video.frameSize = Qt.size(0, 0)
            if (data.picture || data.had) {
                say({}, { monitor: data.pc.monitor !== false })
                video.frameSize = Qt.size(1920, 1080)
                desktopComponent.createObject(video, { width: Qt.binding(() => video.width), height: Qt.binding(() => video.height) })
                if (data.pc.monitor !== false)
                    tryVerify(() => win.fullscreen)
                if (data.left) {
                    win.toggleFullscreen()
                    tryVerify(() => !win.fullscreen)
                }
            }
            if (data.had)
                video.frameSize = Qt.size(0, 0)
            say(data.info, data.pc)
            if (data.bar) {
                win.localNotice = ""
                win.barDown = true
            }
            // The bar follows the window's new size first.
            wait(300)
            if (data.menu)
                findChild(findChild(win.contentItem, "pcScreenStrip"), "pcScreenMore").clicked()
            wait(500)
            write(win.contentItem.parent || win.contentItem, data.tag)
        }

        function test_question_data() {
            return [{ tag: "light" }, { tag: "dark" }]
        }
        function test_question(data) {
            Preferences.colorMode = data.tag
            Prompts.pcMirrorPromptPc = true
            Prompts.pcMirrorPromptDeviceName = "MacBook"
            Prompts.pcMirrorPromptMonitor = true
            Prompts.pcMirrorPromptDeviceId = "pc"
            Prompts.askId = 7
            const win = createTemporaryObject(promptComponent, root)
            verify(win)
            // The answers can be pressed only after a moment.
            wait(2500)
            write(win.contentItem, "question-on-the-other-pc-" + data.tag)
        }
    }
}
