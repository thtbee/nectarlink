// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import org.junit.Assert.assertEquals
import org.junit.Test

class PermissionCardsTest {
    private fun cards(vararg granted: String) =
        listOf("notifications", "battery", "calls", "photos").map { PermissionCard(it, it in granted) }

    @Test
    fun allowingTheCardOnShowMovesToTheNextOneNotAllowedYet() {
        assertEquals(AfterAllow.MoveTo(1), afterAllow(cards("notifications"), shown = 0, asked = "notifications"))
        // Skips what's allowed already.
        assertEquals(AfterAllow.MoveTo(3), afterAllow(cards("notifications", "battery", "calls"), shown = 0, asked = "notifications"))
    }

    @Test
    fun aDeclinedOrHalfAllowedCardStays() {
        // Declined, backed out, or Android's prompt allowed but notification access not yet.
        assertEquals(AfterAllow.Stay, afterAllow(cards(), shown = 0, asked = "notifications"))
    }

    @Test
    fun aGrantedCardOpenedToLookAtStays() {
        assertEquals(AfterAllow.Stay, afterAllow(cards("notifications"), shown = 0, asked = null))
    }

    @Test
    fun aGrantForAnotherCardMovesNothing() {
        assertEquals(AfterAllow.Stay, afterAllow(cards("battery"), shown = 0, asked = "notifications"))
        // Allow was tapped on battery, but the user has gone on to calls since.
        assertEquals(AfterAllow.Stay, afterAllow(cards("battery", "calls"), shown = 2, asked = "battery"))
    }

    @Test
    fun theLastOneFinishesTheStepWithoutGoingBackToOnesPassedOver() {
        assertEquals(AfterAllow.Finished, afterAllow(cards("photos"), shown = 3, asked = "photos"))
        assertEquals(AfterAllow.Finished, afterAllow(cards("calls", "photos"), shown = 2, asked = "calls"))
    }

    @Test
    fun aCardThatIsGoneMovesNothing() {
        assertEquals(AfterAllow.Stay, afterAllow(cards("photos"), shown = 4, asked = "photos"))
        assertEquals(AfterAllow.Stay, afterAllow(emptyList(), shown = 0, asked = "photos"))
    }

    @Test
    fun aNoToNotificationsOpensNothing() {
        for (access in listOf(false, true)) {
            assertEquals(AfterNotificationPrompt.STAY, afterNotificationPrompt(allowed = false, unshown = false, access))
        }
        assertEquals(AfterNotificationPrompt.OPEN_ACCESS, afterNotificationPrompt(allowed = true, unshown = false, access = false))
        assertEquals(AfterNotificationPrompt.STAY, afterNotificationPrompt(allowed = true, unshown = false, access = true))
    }

    @Test
    fun aTapAndroidNoLongerAsksForStillLeadsSomewhere() {
        assertEquals(AfterNotificationPrompt.OPEN_ACCESS, afterNotificationPrompt(allowed = false, unshown = true, access = false))
        assertEquals(AfterNotificationPrompt.OPEN_APP_SETTINGS, afterNotificationPrompt(allowed = false, unshown = true, access = true))
    }
}
