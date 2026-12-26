// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A question that comes up by itself, such as a phone asking to view this PC.
// It opens and closes with `askKey`, which names the question ("" when there's
// none), so Escape or a click outside doesn't keep the next one from opening.
Sheet {
    id: ask
    property string askKey: ""
    // False for a moment after a question comes up or another takes its place, so
    // a click meant for what was there before can't answer it.
    readonly property bool answerReady: armedKey.length > 0 && armedKey === askKey
    property string armedKey: ""
    // Closed without an answer: a no.
    signal refused

    onAskKeyChanged: takeQuestion()
    Component.onCompleted: takeQuestion()
    onOpenedChanged: {
        if (!opened && askKey.length > 0)
            refused()
    }

    // Not "follow": Sheet has one of its own, which moves it in and out.
    function takeQuestion() {
        opened = askKey.length > 0
        if (askKey.length > 0)
            armDelay.restart()
        else
            armDelay.stop()
    }

    Timer {
        id: armDelay
        interval: 1000
        onTriggered: ask.armedKey = ask.askKey
    }
}
