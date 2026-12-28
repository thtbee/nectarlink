// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import org.json.JSONArray
import org.json.JSONObject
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
        assertEquals(empty, ScreenControlsPrefs.decode(empty.asSaved()))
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

        assertEquals(controls, ScreenControlsPrefs.decode(controls.asSaved()))
    }
}

/** As versions before Control PC's pages saved them. */
internal fun ScreenControls.asSaved(): String {
    fun names(actions: List<ScreenAction>) = JSONArray(actions.map { if (it is Builtin) "builtin:${it.id}" else "deck:${(it as ScreenAction.Deck).id}" })
    return JSONObject()
        .put("normal", JSONObject().put("actions", names(normal.actions)).put("touchpad_visible", normal.touchpadVisible))
        .put("fullscreen", JSONObject().put("left_actions", names(fullscreen.leftActions)).put("right_actions", names(fullscreen.rightActions)))
        .toString()
}
