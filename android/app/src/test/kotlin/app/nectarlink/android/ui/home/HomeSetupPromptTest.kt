// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.CoreState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Home's "Permissions & setup" card: what it lists and when it comes back after Hide. */
class HomeSetupPromptTest {

    private val allAllowed = CoreState(
        notificationAccess = true,
        backgroundUnrestricted = true,
        elevated = true,
        inputAccess = true,
        smsAccess = true,
        callAccess = true,
        contactsAccess = true,
        photoAccess = true,
    )

    @Test
    fun listsWhatIsStillMissing() {
        assertTrue(HomeSetupPrompt.missing(allAllowed).isEmpty())

        val state = allAllowed.copy(notificationAccess = false, smsAccess = false, backgroundUnrestricted = false)
        assertEquals(
            setOf(HomeSetupPrompt.NOTIFICATIONS, HomeSetupPrompt.SMS, HomeSetupPrompt.BACKGROUND),
            HomeSetupPrompt.missing(state),
        )
        // The Play build's apps list, until it's allowed.
        assertEquals(setOf(HomeSetupPrompt.APPS), HomeSetupPrompt.missing(allAllowed, appsShared = false))
        // Without Elevated: clipboard sync, and control unless Assist is on or blocked (#541).
        val noElevated = allAllowed.copy(elevated = false, inputAccess = false)
        assertEquals(setOf(HomeSetupPrompt.CLIPBOARD, HomeSetupPrompt.CONTROL), HomeSetupPrompt.missing(noElevated))
        assertEquals(
            setOf(HomeSetupPrompt.CLIPBOARD),
            HomeSetupPrompt.missing(noElevated.copy(assistBlocked = true)),
        )
    }

    @Test
    fun aPhoneThatKeepsClosingTheAppIsAskedForItsOwnSetting() {
        val closed = allAllowed.copy(closedOften = true)
        assertEquals(setOf(HomeSetupPrompt.CLOSED), HomeSetupPrompt.missing(closed))
        assertEquals(setOf(HomeSetupPrompt.CLOSED), HomeSetupPrompt.needed(HomeSetupPrompt.missing(closed)))
        // Android's own battery setting comes first.
        assertEquals(
            setOf(HomeSetupPrompt.BACKGROUND),
            HomeSetupPrompt.missing(closed.copy(backgroundUnrestricted = false)),
        )
    }

    @Test
    fun onlyTheEssentialsAreAskedForUntilAPcAskedForMore() {
        val missing = setOf(HomeSetupPrompt.NOTIFICATIONS, HomeSetupPrompt.SMS, HomeSetupPrompt.PHOTOS, HomeSetupPrompt.CLIPBOARD)
        assertEquals(setOf(HomeSetupPrompt.NOTIFICATIONS), HomeSetupPrompt.needed(missing))
        assertEquals(setOf(HomeSetupPrompt.NOTIFICATIONS, HomeSetupPrompt.SMS), HomeSetupPrompt.needed(missing, wanted = setOf("sms")))
        assertTrue(HomeSetupPrompt.needed(missing - HomeSetupPrompt.NOTIFICATIONS).isEmpty())
    }

    @Test
    fun hiddenUntilSomethingNewNeedsSettingUp() {
        val missing = setOf(HomeSetupPrompt.NOTIFICATIONS, HomeSetupPrompt.CALLS)
        // Never hidden: shows while something is missing.
        assertTrue(HomeSetupPrompt.shouldShow(missing, hidden = emptySet()))
        assertFalse(HomeSetupPrompt.shouldShow(emptySet(), hidden = emptySet()))

        val hidden = HomeSetupPrompt.hide(missing, hidden = emptySet())
        assertFalse(HomeSetupPrompt.shouldShow(missing, hidden))
        // Allowing one of them keeps it hidden.
        assertFalse(HomeSetupPrompt.shouldShow(setOf(HomeSetupPrompt.CALLS), hidden))
        // Something it hasn't listed before brings it back (the count went up).
        val more = missing + HomeSetupPrompt.PHOTOS
        assertTrue(HomeSetupPrompt.shouldShow(more, hidden))
        // A different one, even with the same count, brings it back too.
        assertTrue(HomeSetupPrompt.shouldShow(setOf(HomeSetupPrompt.CALLS, HomeSetupPrompt.SMS), hidden))

        // Hiding again remembers both lots.
        val hiddenAgain = HomeSetupPrompt.hide(more, hidden)
        assertEquals(missing + HomeSetupPrompt.PHOTOS, hiddenAgain)
        assertFalse(HomeSetupPrompt.shouldShow(more, hiddenAgain))
        assertFalse(HomeSetupPrompt.shouldShow(missing, hiddenAgain))
    }
}
