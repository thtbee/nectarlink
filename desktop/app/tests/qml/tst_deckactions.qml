// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

TestCase {
    name: "DeckActions"
    DeckPage { id: deck; width: 800; height: 640 }

    function test_local_actions_and_saved_steps() {
        deck.onMac = true
        const choices = deck.stepChoices.map(c => c.id)
        verify(!choices.includes("shortcut"))
        verify(!choices.includes("zoom_in"))
        verify(choices.includes("run_command"))
        const obs = { kind: "run_command", param: "obs:record" }
        const keys = { kind: "shortcut", param: "c" }
        verify(deck.canTest(obs))
        verify(!deck.canTest(keys))
        for (const kind of ["macro", "toggle"]) {
            const saved = { kind: kind, param: JSON.stringify([obs, keys]) }
            verify(!deck.canTest(saved))
            verify(deck.canTest({ kind: kind, param: JSON.stringify([obs, { kind: "volume_up" }]) }))
        }
        // A Mac's words, also for a tile nobody renamed.
        const lock = () => deck.actionChoices.find(c => c.id === "lock_pc").label
        const group = () => deck.actionGroups.find(g => g.id === "pc").title
        compare(lock(), "Lock Mac")
        compare(deck.defaultName("lock_pc"), "Lock Mac")
        compare(group(), "This Mac")
        deck.onMac = false
        compare(lock(), "Lock PC")
        compare(deck.defaultName("lock_pc"), "Lock PC")
        compare(group(), "This PC")
        verify(deck.canTest(keys))
        verify(deck.stepChoices.some(c => c.id === "zoom_in"))
    }
}
