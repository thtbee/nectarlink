// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import android.hardware.biometrics.BiometricPrompt
import app.nectarlink.android.unlock.UnlockPromptRules.Ending
import app.nectarlink.core.UnlockRefusal
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UnlockPromptRulesTest {
    // BiometricPrompt's error codes.
    private val hwUnavailable = 1
    private val unableToProcess = 2
    private val timeout = 3
    private val noSpace = 4
    private val canceled = 5
    private val lockout = 7
    private val lockoutPermanent = 9
    private val vendor = 8
    private val userCanceled = 10
    private val noBiometrics = 11
    private val hwNotPresent = 12
    private val negativeButton = 13
    private val noDeviceCredential = 14
    private val securityUpdateRequired = 15

    private fun retry(
        code: Int = canceled,
        sinceMs: Long = 120,
        locked: Boolean = true,
        cancelledHere: Boolean = false,
        retried: Boolean = false,
    ) = UnlockPromptRules.retryAfterUnlock(code, sinceMs, locked, cancelledHere, retried)

    @Test
    fun `the constants match BiometricPrompt`() {
        assertEquals(BiometricPrompt.BIOMETRIC_ERROR_CANCELED, UnlockPromptRules.ERROR_CANCELED)
        assertEquals(BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT, UnlockPromptRules.ERROR_TIMEOUT)
        assertEquals(BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT, UnlockPromptRules.ERROR_LOCKOUT)
        assertEquals(BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT, UnlockPromptRules.ERROR_LOCKOUT_PERMANENT)
        assertEquals(BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED, UnlockPromptRules.ERROR_USER_CANCELED)
        assertEquals(negativeButton, UnlockPromptRules.ERROR_NEGATIVE_BUTTON)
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

    @Test
    fun `only the owner's no is a refusal`() {
        for (code in listOf(userCanceled, negativeButton, lockout, lockoutPermanent)) {
            assertEquals("code $code", Ending.REFUSED, UnlockPromptRules.ending(code))
        }
    }

    @Test
    fun `a sensor that waited in vain is no answer`() {
        assertEquals(Ending.UNANSWERED, UnlockPromptRules.ending(timeout))
    }

    @Test
    fun `a prompt the phone closed by itself is no refusal`() {
        // The lock screen or the system took it away (#929), or the sensor couldn't be used.
        val closed = listOf(
            hwUnavailable, unableToProcess, noSpace, canceled, vendor, noBiometrics, hwNotPresent,
            noDeviceCredential, securityUpdateRequired,
        )
        for (code in closed) {
            assertEquals("code $code", Ending.DISMISSED, UnlockPromptRules.ending(code))
        }
        // A code from a newer Android, or a phone's own, isn't taken for a no either.
        assertEquals(Ending.DISMISSED, UnlockPromptRules.ending(0))
        assertEquals(Ending.DISMISSED, UnlockPromptRules.ending(1_000))
    }

    @Test
    fun `the PC counts a no or no answer, never a closed prompt`() {
        assertTrue(UnlockPromptRules.refusal(Ending.REFUSED) is UnlockRefusal.Declined)
        assertTrue(UnlockPromptRules.refusal(Ending.UNANSWERED) is UnlockRefusal.Declined)
        assertTrue(UnlockPromptRules.refusal(Ending.DISMISSED) is UnlockRefusal.Dismissed)
        // Ended without a noted reason: the wait ran out.
        assertTrue(UnlockPromptRules.refusal(null) is UnlockRefusal.Declined)
    }

    @Test
    fun `each error code reaches the PC as the answer it is`() {
        assertTrue(UnlockPromptRules.refusal(UnlockPromptRules.ending(userCanceled)) is UnlockRefusal.Declined)
        assertTrue(UnlockPromptRules.refusal(UnlockPromptRules.ending(lockout)) is UnlockRefusal.Declined)
        assertTrue(UnlockPromptRules.refusal(UnlockPromptRules.ending(timeout)) is UnlockRefusal.Declined)
        assertTrue(UnlockPromptRules.refusal(UnlockPromptRules.ending(canceled)) is UnlockRefusal.Dismissed)
        assertTrue(UnlockPromptRules.refusal(UnlockPromptRules.ending(hwUnavailable)) is UnlockRefusal.Dismissed)
    }

    @Test
    fun `the account shows only on an unlocked phone`() {
        assertFalse(UnlockPromptRules.showsAccount(keyguardLocked = true))
        assertTrue(UnlockPromptRules.showsAccount(keyguardLocked = false))
    }
}
