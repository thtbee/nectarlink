// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import java.security.KeyStoreException
import java.security.ProviderException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class StrongBoxFallbackTest {
    @Test
    fun strongBoxWhenItWorks() {
        val tried = mutableListOf<Boolean>()
        val made = UnlockKeys.strongBoxOrNot(make = { tried += it; "key" }, strongBoxFailed = { fail("no failure") })
        assertEquals("key" to true, made)
        assertEquals(listOf(true), tried)
    }

    @Test
    fun anyStrongBoxFailureFallsBackToTheRegularStorage() {
        // #578: some keystores throw these instead of StrongBoxUnavailableException.
        for (refusal in listOf(ProviderException("no"), KeyStoreException("no"), IllegalStateException("no"))) {
            val seen = mutableListOf<Exception>()
            val made = UnlockKeys.strongBoxOrNot(
                make = { strongBox -> if (strongBox) throw refusal else "key" },
                strongBoxFailed = { seen += it },
            )
            assertEquals("key" to false, made)
            assertEquals(listOf<Exception>(refusal), seen)
        }
    }

    @Test
    fun onlyTheRegularStorageOnceStrongBoxCouldNotReadItsOwnKey() {
        // #1734: it makes the key and wraps with it, so nothing fails here to fall back on.
        val tried = mutableListOf<Boolean>()
        val made = UnlockKeys.strongBoxOrNot(
            tryStrongBox = false,
            make = { tried += it; "key" },
            strongBoxFailed = { fail("StrongBox wasn't asked") },
        )
        assertEquals("key" to false, made)
        assertEquals(listOf(false), tried)
    }

    @Test
    fun bothFailingThrowsTheRegularStoragesErrorWithStrongBoxsAttached() {
        val strongBox = ProviderException("StrongBox")
        val regular = KeyStoreException("regular")
        try {
            UnlockKeys.strongBoxOrNot<String>(make = { if (it) throw strongBox else throw regular }, strongBoxFailed = {})
            fail("should throw")
        } catch (e: KeyStoreException) {
            assertSame(regular, e)
            assertTrue(e.suppressed.contains(strongBox))
        }
    }
}
