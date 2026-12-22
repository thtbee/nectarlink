// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The ringing and remote control sheets reach the Prompts singleton, which
// holds what AppController held for what asks the user to act: each opens
// on Prompts' ask and answers through it.
Item {
    id: root
    width: 800
    height: 600

    MainRingingSheet { id: ringing }
    MainRemotePromptSheet { id: remote }
    MainPcMirrorPromptSheet { id: mirror }
    MainPcAudioPromptSheet { id: sound }
    MainContinuityPasteSheet { id: paste }

    function findButton(item, text) {
        if (item.text === text && item.clicked !== undefined)
            return item
        for (let i = 0; i < item.children.length; i++) {
            const found = findButton(item.children[i], text)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "Prompts"
        when: windowShown

        function init() {
            Prompts.calls = []
            Prompts.ringingFrom = ""
            Prompts.remotePromptDeviceId = ""
            Prompts.remotePromptDeviceName = ""
            Prompts.pcMirrorPromptDeviceId = ""
            Prompts.pcAudioPromptDeviceId = ""
            HomeDiscovery.continuityPastePromptVisible = false
        }

        // Each sheet with how its question comes up; as the app does, with a new number.
        function sheets() {
            return [
                { sheet: remote, ask: () => Prompts.remotePromptDeviceId = "abc123" },
                { sheet: mirror, ask: () => Prompts.pcMirrorPromptDeviceId = "abc123" },
                { sheet: sound, ask: () => Prompts.pcAudioPromptDeviceId = "abc123" },
                { sheet: paste, ask: () => HomeDiscovery.continuityPastePromptVisible = true },
            ]
        }

        function test_a_question_closed_with_escape_or_outside_opens_the_next_time() {
            for (const one of sheets()) {
                for (const close of [() => keyClick(Qt.Key_Escape), () => mouseClick(root, 4, 4)]) {
                    Prompts.askId++
                    one.ask()
                    verify(one.sheet.opened, one.sheet + " opens")
                    tryCompare(one.sheet, "topmost", true)
                    close()
                    tryCompare(one.sheet, "opened", false)
                }
            }
        }

        function test_an_allow_waits_a_moment_and_again_for_another_question() {
            Prompts.askId++
            Prompts.pcMirrorPromptDeviceId = "abc123"
            const once = findButton(mirror, qsTranslate("MainWindow", "Allow once"))
            const always = findButton(mirror, qsTranslate("MainWindow", "Allow for this device"))
            verify(once && always)
            compare([once.variant, always.variant], ["fill", "tonal"])
            verify(!once.enabled && !always.enabled)
            tryCompare(once, "enabled", true, 3000)
            // The next question takes its place in the open sheet.
            Prompts.askId++
            Prompts.pcMirrorPromptDeviceId = "def456"
            verify(mirror.opened)
            verify(!once.enabled)
            tryCompare(once, "enabled", true, 3000)
            once.clicked()
            compare(Prompts.calls, ["allowPcMirrorOnce|def456|false"])
        }

        function test_ringing_opens_and_stops_through_prompts() {
            verify(!ringing.opened)
            Prompts.ringingFrom = "Pixel 9"
            verify(ringing.opened)
            const stop = findButton(ringing, qsTranslate("MainWindow", "Stop ringing"))
            verify(stop)
            stop.clicked()
            compare(Prompts.calls, ["stopRinging"])
            verify(!ringing.opened)
        }

        function test_allow_remote_control_answers_through_prompts() {
            Prompts.askId++
            Prompts.remotePromptDeviceName = "Pixel 9"
            Prompts.remotePromptDeviceId = "abc123"
            verify(remote.opened)
            const allow = findButton(remote, qsTranslate("MainWindow", "Allow"))
            verify(allow)
            allow.clicked()
            compare(Prompts.calls, ["allowRemoteInput|abc123"])
            verify(!remote.opened)
        }
    }
}
