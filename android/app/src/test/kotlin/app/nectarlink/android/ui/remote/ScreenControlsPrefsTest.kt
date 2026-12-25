// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import org.junit.Assert.assertEquals
import org.junit.Test

class ScreenControlsPrefsTest {
    @Test
    fun anEmptyLayoutDoesNotRestoreTheDefaultButtons() {
        val empty = ScreenControls(
            normal = ScreenControls.Normal(actions = emptyList(), touchpadVisible = false),
            fullscreen = ScreenControls.Fullscreen(leftActions = emptyList(), rightActions = emptyList()),
        )

        assertEquals(ScreenControls.Default, ScreenControlsPrefs.decode(null))
        assertEquals(empty, ScreenControlsPrefs.decode(ScreenControlsPrefs.encode(empty)))
    }

    @Test
    fun actionOrderAndDeckReferencesRoundTripInEachPanel() {
        val deck = ScreenAction.Deck("tile_1.c94dcf4b-8dd1-4cc7-98e0-8ca1d39300ca")
        val controls = ScreenControls(
            normal = ScreenControls.Normal(actions = listOf(deck, Builtin.Keyboard, Builtin.RightClick)),
            fullscreen = ScreenControls.Fullscreen(
                leftActions = listOf(Builtin.Monitor, deck),
                rightActions = listOf(Builtin.Undo, Builtin.Copy),
            ),
        )

        assertEquals(controls, ScreenControlsPrefs.decode(ScreenControlsPrefs.encode(controls)))
    }
}
