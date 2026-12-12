// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class StartupPromptTest {
    @Test
    fun disclosureDefersStartupChoicesEvenWhenClipboardBecomesAvailable() {
        fun next(disclosing: Boolean, count: Boolean, clipboard: Boolean) =
            startupPrompt(disclosing, pairingLink = false, dailyCount = count, clipboard = clipboard, notifications = true)

        assertEquals(StartupPrompt.Disclosure, next(true, true, false))
        assertEquals(StartupPrompt.Disclosure, next(true, true, true))
        assertEquals(StartupPrompt.DailyCount, next(false, true, true))
        assertEquals(StartupPrompt.Clipboard, next(false, false, true))
        assertEquals(StartupPrompt.Notifications, next(false, false, false))
    }

    @Test
    fun unpairedStartupReleasesNetworkPromptAfterLinkAndCount() {
        fun next(link: Boolean, count: Boolean) =
            startupPrompt(disclosing = false, pairingLink = link, dailyCount = count, clipboard = false, notifications = false)

        assertEquals(StartupPrompt.PairingLink, next(true, true))
        assertEquals(StartupPrompt.DailyCount, next(false, true))
        assertNull(next(false, false))
    }
}
