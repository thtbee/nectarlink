// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.unlock

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UnlockPromptRulesTest {
    // BiometricPrompt's error codes.
    private val hwUnavailable = 1
    private val timeout = 3
    private val canceled = 5
    private val lockout = 7
    private val lockoutPermanent = 9
    private val userCanceled = 10
    private val negativeButton = 13

    private fun retry(
        code: Int = canceled,
        sinceMs: Long = 120,
        locked: Boolean = true,
        cancelledHere: Boolean = false,
        retried: Boolean = false,
    ) = UnlockPromptRules.retryAfterUnlock(code, sinceMs, locked, cancelledHere, retried)

    @Test
    fun `the constant matches BiometricPrompt`() {
        assertEquals(android.hardware.biometrics.BiometricPrompt.BIOMETRIC_ERROR_CANCELED, UnlockPromptRules.ERROR_CANCELED)
    }

    @Test
    fun `a quick system cancel on a locked phone unlocks the phone first`() {
        assertTrue(retry())
        assertTrue(retry(sinceMs = 0))
        assertTrue(retry(sinceMs = UnlockPromptRules.QUICK_CANCEL_MS))
    }

    @Test
    fun `only once per request`() {
        assertFalse(retry(retried = true))
    }

    @Test
    fun `not on an unlocked phone`() {
        assertFalse(retry(locked = false))
    }

    @Test
    fun `not when the prompt stayed up a while`() {
        // The owner had it in front of them; a later close is theirs, the power button or the PC's.
        assertFalse(retry(sinceMs = UnlockPromptRules.QUICK_CANCEL_MS + 1))
        assertFalse(retry(sinceMs = 20_000))
        // A clock that went backwards isn't a quick cancel either.
        assertFalse(retry(sinceMs = -1))
    }

    @Test
    fun `not when this app or the PC cancelled it`() {
        assertFalse(retry(cancelledHere = true))
    }

    @Test
    fun `a real answer is never retried`() {
        for (code in listOf(hwUnavailable, timeout, lockout, lockoutPermanent, userCanceled, negativeButton)) {
            for (locked in listOf(true, false)) {
                assertFalse("code $code, locked $locked", retry(code = code, locked = locked))
            }
        }
    }
}
