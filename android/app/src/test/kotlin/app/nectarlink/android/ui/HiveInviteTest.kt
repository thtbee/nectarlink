// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class HiveInviteTest {
    @Test
    fun the_invite_comes_back_only_for_a_new_release_line() {
        assertEquals("0.1", Preferences.releaseLine("0.1.6-nightly.14"))
        assertEquals("0.1", Preferences.releaseLine("0.1.5"))
        assertEquals("1.0", Preferences.releaseLine("1.0.0-nightly.3+canary.abc"))
        // Nightlies and patches of one line share it; the next line doesn't.
        assertEquals(Preferences.releaseLine("0.1.6-nightly.13"), Preferences.releaseLine("0.1.6-nightly.14"))
        assertNotEquals(Preferences.releaseLine("0.1.9"), Preferences.releaseLine("0.2.0-nightly.1"))
    }
}
