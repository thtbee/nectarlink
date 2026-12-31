// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Every Quit asks only when quitting would cut something off, and the first
// close of the main window asks once on a new install (#814).
Item {
    id: root
    width: 520
    height: 420

    QuitFlow { id: flow }

    QuitSheet { id: quitSheet }

    FirstCloseSheet { id: firstClose }

    SignalSpy { id: kept; target: firstClose; signalName: "keepRunning" }
    SignalSpy { id: quitChosen; target: firstClose; signalName: "quit" }

    property var presented: null
    property int presentCalls: 0

    function present(lines) {
        root.presentCalls++
        root.presented = lines
        return true
    }

    function state(overrides) {
        const s = { os: "windows", trayAvailable: true, paired: true, closeToTray: true, closeChoiceMade: true }
        for (const k in overrides)
            s[k] = overrides[k]
        return s
    }

    TestCase {
        name: "QuitFlow"
        when: windowShown

        function init() {
            AppController.liveWorkJson = "[]"
            AppController.quitNowCalls = 0
            AppController.quitAppCalls = 0
            Preferences.closeToTray = true
            Preferences.closeChoiceMade = false
            root.presented = null
            root.presentCalls = 0
            quitSheet.close()
            firstClose.close()
            kept.clear()
            quitChosen.clear()
        }

        function test_quits_at_once_when_nothing_is_live() {
            verify(flow.ask(root.present))
            compare(AppController.quitNowCalls, 1)
            compare(root.presentCalls, 0, "no sheet with nothing to lose")
        }

        function test_sound_with_a_phone_is_named() {
            compare(flow.liveLines([
                { kind: "phoneMic", device: "Pixel 9" },
                { kind: "phoneSound", device: "Pixel 9" },
                { kind: "pcSound", device: "Pixel 9" }
            ]), [
                "Pixel 9's microphone is in use on this PC.",
                "Pixel 9's sound is playing on this PC.",
                "This PC's sound is playing on Pixel 9."
            ])
        }

        function test_a_phone_that_is_the_gamepad_is_named() {
            compare(flow.liveLines([{ kind: "gamepad", device: "Pixel 9" }]), ["Pixel 9 is the gamepad for this PC."])
        }

        function test_asks_when_something_live_would_stop() {
            AppController.liveWorkJson = JSON.stringify([
                { kind: "sending", device: "Pixel 9", files: 1 },
                { kind: "sharingScreen", device: "Pixel 9" }
            ])
            verify(!flow.ask(root.present))
            compare(AppController.quitNowCalls, 0, "it waits for the answer")
            compare(root.presented, ["A file is still sending to Pixel 9. It continues when you open NectarLink again.",
                "Pixel 9 is watching this PC's screen."])
        }

        function test_quits_when_there_is_no_window_to_ask_in() {
            AppController.liveWorkJson = JSON.stringify([{ kind: "update" }])
            verify(flow.ask(() => false))
            compare(AppController.quitNowCalls, 1)
        }

        function test_unreadable_live_work_quits() {
            AppController.liveWorkJson = "not json"
            verify(flow.ask(root.present))
            compare(AppController.quitNowCalls, 1)
        }

        function test_every_kind_has_its_line() {
            compare(flow.liveLines([
                { kind: "sending", device: "Pixel 9", files: 3 },
                { kind: "receiving", device: "Pixel 9", files: 1 },
                { kind: "receiving", device: "Galaxy", files: 2 },
                { kind: "callAudio" },
                { kind: "mirroring", device: "Pixel 9" },
                { kind: "recording", device: "Galaxy" },
                { kind: "webcam", device: "Pixel 9" },
                { kind: "update" },
                { kind: "somethingNewer" }
            ]), [
                "3 files are still sending to Pixel 9. They continue when you open NectarLink again.",
                "A file is still coming from Pixel 9. It continues when you open NectarLink again.",
                "2 files are still coming from Galaxy. They continue when you open NectarLink again.",
                "A call is using this PC's speakers and microphone.",
                "Pixel 9's screen is open on this PC.",
                "Galaxy's screen is being recorded.",
                "Pixel 9's camera is in use as a webcam.",
                "An update is downloading."
            ])
        }

        function test_the_sheet_lists_what_stops_and_cancel_keeps_running() {
            quitSheet.ask(["A file is still sending to Pixel 9."])
            verify(quitSheet.opened)
            compare(quitSheet.lines.length, 1)
            const buttons = [findChild(quitSheet, "quitCancel"), findChild(quitSheet, "quitConfirm")]
            verify(buttons[0] !== null && buttons[1] !== null)
            compare(buttons[0].text, "Cancel")
            verify(buttons[0].activeFocus, "Cancel has the focus")
            buttons[0].clicked()
            verify(!quitSheet.opened)
            compare(AppController.quitNowCalls, 0)

            quitSheet.ask(["A file is still sending to Pixel 9."])
            compare(buttons[1].text, "Quit")
            buttons[1].clicked()
            verify(!quitSheet.opened)
            compare(AppController.quitNowCalls, 1)
        }

        function test_closing_with_no_tray_quits() {
            compare(flow.closeAction(root.state({ trayAvailable: false })), "quit")
            compare(flow.closeAction(root.state({ trayAvailable: false, closeChoiceMade: false })), "quit",
                    "and never asks")
        }

        function test_the_first_close_asks_on_a_new_install_once_paired() {
            compare(flow.closeAction(root.state({ closeChoiceMade: false })), "ask")
            compare(flow.closeAction(root.state({ closeChoiceMade: false, os: "linux" })), "ask")
            compare(flow.closeAction(root.state({ closeChoiceMade: false, paired: false })), "quit",
                    "nothing to keep running for before pairing")
        }

        function test_a_mac_is_never_asked() {
            compare(flow.closeAction(root.state({ closeChoiceMade: false, os: "osx" })), "hide")
            compare(flow.closeAction(root.state({ closeChoiceMade: false, os: "osx", closeToTray: false })), "quit")
        }

        function test_the_choice_decides_once_made() {
            compare(flow.closeAction(root.state({ closeToTray: true })), "hide")
            compare(flow.closeAction(root.state({ closeToTray: false })), "quit")
            compare(flow.closeAction(root.state({ closeToTray: true, paired: false })), "hide")
        }

        function test_keep_running_answers_the_first_close() {
            firstClose.ask()
            verify(firstClose.opened)
            firstClose.answer(true)
            verify(!firstClose.opened)
            verify(Preferences.closeToTray)
            verify(Preferences.closeChoiceMade)
            compare(kept.count, 1)
            compare(quitChosen.count, 0)
        }

        function test_quit_answers_the_first_close() {
            firstClose.ask()
            firstClose.answer(false)
            verify(!Preferences.closeToTray)
            verify(Preferences.closeChoiceMade)
            compare(quitChosen.count, 1)
            compare(kept.count, 0)
        }

        function test_escape_saves_nothing_and_asks_again() {
            firstClose.ask()
            keyClick(Qt.Key_Escape)
            verify(!firstClose.opened)
            verify(!Preferences.closeChoiceMade, "the next close asks again")
            verify(Preferences.closeToTray)
            compare(kept.count + quitChosen.count, 0)
        }
    }
}
