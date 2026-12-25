// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import app.nectarlink.core.UnlockRefusal
import java.security.spec.InvalidKeySpecException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class UnlockKeysTest {
    @Test
    fun hardwareEnforcedKeyIsAcceptedWithoutDeleting() {
        var deleted = false
        val key = UnlockKeys.requireHardwareEnforced(
            key = "aes-key",
            onRefused = { deleted = true },
            isEnforced = { true },
        )
        assertEquals("aes-key", key)
        assertFalse(deleted)
    }

    @Test
    fun keyWithoutHardwareEnforcementIsDeletedAndThrowsUnsupported() {
        var deleted = false
        try {
            UnlockKeys.requireHardwareEnforced(
                key = "aes-key",
                onRefused = { deleted = true },
                isEnforced = { false },
            )
            fail("expected UnlockRefusal.Unsupported")
        } catch (_: UnlockRefusal.Unsupported) {
            assertTrue(deleted)
        }
    }

    @Test
    fun keySpecFailureDeletesKeyAndRethrows() {
        var deleted = false
        val failure = InvalidKeySpecException("no key info")
        try {
            UnlockKeys.requireHardwareEnforced(
                key = "aes-key",
                onRefused = { deleted = true },
                isEnforced = { throw failure },
            )
            fail("expected InvalidKeySpecException")
        } catch (e: InvalidKeySpecException) {
            assertSame(failure, e)
            assertTrue(deleted)
        }
    }

    @Test
    fun strongBoxFallbackCleansUpWhenHardwareEnforcementRefusesBothStorages() {
        var deletedCount = 0
        var strongBoxFailedCount = 0
        try {
            UnlockKeys.strongBoxOrNot(
                make = { strongBox ->
                    UnlockKeys.requireHardwareEnforced(
                        key = if (strongBox) "sb" else "tee",
                        onRefused = { deletedCount++ },
                        isEnforced = { false },
                    )
                },
                strongBoxFailed = { strongBoxFailedCount++ },
            )
            fail("expected UnlockRefusal.Unsupported")
        } catch (e: UnlockRefusal.Unsupported) {
            assertEquals(2, deletedCount)
            assertEquals(1, strongBoxFailedCount)
            assertTrue(e.suppressed.any { it is UnlockRefusal.Unsupported })
        }
    }

    @Test
    fun `a key made by setting up again belongs to the same PC and user only`() {
        assertTrue(UnlockKeys.isFor("nl-unlock-aa-bb", "nl-unlock-aa-bb"))
        assertTrue(UnlockKeys.isFor("nl-unlock-aa-bb", "nl-unlock-aa-bb.1234"))
        assertFalse(UnlockKeys.isFor("nl-unlock-aa-bb", "nl-unlock-aa-bbcc"))
        assertFalse(UnlockKeys.isFor("nl-unlock-aa-bb", "nl-unlock-aa-cc.1234"))
    }
}
