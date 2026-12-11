// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import app.nectarlink.android.ui.desk.DeskPage
import app.nectarlink.android.ui.desk.DeskPages
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** #1356: Back from the Deck, remote, or full-screen overlay opened on the Desk clock comes back to the clock. */
class DeskBackRouteTest {
    private fun route(deck: String? = null, remote: String? = null, desk: String? = null) =
        pcFeatureRoute(chat = null, webcam = null, record = null, deck = deck, remote = remote, desk = desk)

    @Test
    fun the_deck_opens_over_the_clock_and_back_returns_to_it() {
        assertEquals(ScreenRoute.Deck("pc"), route(deck = "pc", desk = "pc"))
        // Back clears only the Deck.
        assertEquals(ScreenRoute.Desk("pc"), route(desk = "pc"))
    }

    @Test
    fun the_remote_opens_over_the_clock_and_back_returns_to_it() {
        assertEquals(ScreenRoute.Remote("pc"), route(remote = "pc", desk = "pc"))
        assertEquals(ScreenRoute.Desk("pc"), route(desk = "pc"))
    }

    @Test
    fun pager_back_returns_to_clock_before_leaving_desk_route() {
        assertEquals(DeskPages.BackAction.ReturnToClock, DeskPages.backAction(DeskPage.Deck, customizing = false, awake = false))
        assertEquals(DeskPages.BackAction.ReturnToClock, DeskPages.backAction(DeskPage.Remote, customizing = false, awake = false))
        assertEquals(DeskPages.BackAction.ExitDesk, DeskPages.backAction(DeskPage.Clock, customizing = false, awake = false))
    }

    @Test
    fun without_the_clock_back_goes_home() {
        assertEquals(ScreenRoute.Deck("pc"), route(deck = "pc"))
        assertEquals(ScreenRoute.Remote("pc"), route(remote = "pc"))
        assertNull(route())
    }
}
