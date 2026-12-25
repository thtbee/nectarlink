// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class StartupPromptTest {
    @Test
    fun oneAtATimeAndAndroidsNotificationPromptLast() {
        assertEquals(StartupPrompt.Disclosure, startupPrompt(disclosing = true, pairingLink = true, notifications = true))
        assertEquals(StartupPrompt.PairingLink, startupPrompt(disclosing = false, pairingLink = true, notifications = true))
        assertEquals(StartupPrompt.Notifications, startupPrompt(disclosing = false, pairingLink = false, notifications = true))
    }

    /** In every build: nothing pops up before the user does something. */
    @Test
    fun aFreshInstallOpensWithNoPrompt() {
        assertNull(startupPrompt(disclosing = false, pairingLink = false, notifications = false))
        assertEquals(
            listOf(StartupPrompt.Disclosure, StartupPrompt.PairingLink, StartupPrompt.Notifications),
            StartupPrompt.entries.toList(),
        )
    }
}
