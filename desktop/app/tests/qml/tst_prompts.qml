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
