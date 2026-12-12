// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/pages" as Pages

Item {
    Pages.DeckPage { id: page }

    TestCase {
        name: "DeckPage"

        function test_screenOffChoices() {
            for (const supported of [true, false]) {
                DeckController.screenOffSupported = supported
                for (const choices of [page.availableChoices, page.stepChoices]) {
                    compare(choices.some(c => c.id === "screen_off"), supported)
                    verify(choices.some(c => c.id === "lock_pc"))
                }
            }
        }
    }
}
