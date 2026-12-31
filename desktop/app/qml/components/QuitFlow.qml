// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Quitting and closing the main window (#814), in one place, so every way to
// quit (the keyboard, Settings, the palette, the tray, the Island, the macOS
// app menu, a close set to quit) asks the same question.
QtObject {
    function later(files) {
        return files === 1 ? qsTr("It continues when you open NectarLink again.")
            : qsTr("They continue when you open NectarLink again.")
    }

    // What quitting would stop (`AppController.liveWork()`, from quit.rs),
    // worded for the quit sheet, one line each.
    function liveLines(live) {
        const lines = []
        for (let i = 0; i < live.length; i++) {
            const item = live[i]
            const files = item.files || 1
            switch (item.kind) {
            // Transfers carry on where they stopped, so quitting loses nothing.
            case "sending":
                lines.push((files === 1
                    ? qsTr("A file is still sending to %1.").arg(item.device)
                    : qsTr("%n files are still sending to %1.", "", files).arg(item.device)) + " " + later(files))
                break
            case "receiving":
                lines.push((files === 1
                    ? qsTr("A file is still coming from %1.").arg(item.device)
                    : qsTr("%n files are still coming from %1.", "", files).arg(item.device)) + " " + later(files))
                break
            case "callAudio":
                lines.push(qsTr("A call is using this PC's speakers and microphone."))
                break
            case "sharingScreen":
                lines.push(qsTr("%1 is watching this PC's screen.").arg(item.device))
                break
            case "mirroring":
                lines.push(qsTr("%1's screen is open on this PC.").arg(item.device))
                break
            case "recording":
                lines.push(qsTr("%1's screen is being recorded.").arg(item.device))
                break
            case "webcam":
                lines.push(qsTr("%1's camera is in use as a webcam.").arg(item.device))
                break
            case "phoneMic":
                lines.push(qsTr("%1's microphone is in use on this PC.").arg(item.device))
                break
            case "phoneSound":
                lines.push(qsTr("%1's sound is playing on this PC.").arg(item.device))
                break
            case "pcSound":
                lines.push(qsTr("This PC's sound is playing on %1.").arg(item.device))
                break
            case "gamepad":
                lines.push(qsTr("%1 is the gamepad for this PC.").arg(item.device))
                break
            case "adbCommand":
                lines.push(qsTr("An adb command is still running on %1.").arg(item.device))
                break
            case "update":
                lines.push(qsTr("An update is downloading."))
                break
            }
        }
        return lines
    }

    // The lines for what's live right now.
    function currentLines() {
        let live = []
        try {
            live = JSON.parse(AppController.liveWork())
        } catch (e) {}
        return liveLines(Array.isArray(live) ? live : [])
    }

    // Quits at once when nothing live would stop. Otherwise `present(lines)`
    // shows the quit sheet and returns true; when it can't (no window), it
    // quits after all. Returns whether it quit.
    function ask(present) {
        const lines = currentLines()
        if (lines.length === 0 || !present(lines)) {
            AppController.quitNow()
            return true
        }
        return false
    }

    // What closing the main window does, from
    // { os, trayAvailable, paired, closeToTray, closeChoiceMade }:
    // "ask" (the first-close question), "hide" (keep running in the tray or
    // the menu bar) or "quit".
    function closeAction(state) {
        // Nowhere to keep running: an invisible app would be left behind.
        if (!state.trayAvailable)
            return "quit"
        // A Mac window closes and the app stays in the menu bar, as Macs do:
        // never asked. Before a phone is paired there's nothing to keep
        // running for.
        if (!state.closeChoiceMade && state.os !== "osx")
            return state.paired ? "ask" : "quit"
        return state.closeToTray ? "hide" : "quit"
    }
}
