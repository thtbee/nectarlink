// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.lang.reflect.InvocationTargetException

/** Per-display input injection diagnostics (#1509). */
class InputDiagTest {
    @Test
    fun logsFirstSuccessPerDisplayAndSuppressesRepeats() {
        val diag = InputDiag(repeatFailureMs = 1_000L)
        assertEquals(
            "inject display=0 touch ok",
            diag.recordResult(0, "touch", injected = true, hasSetDisplayId = true, eventDisplay = null, nowMs = 100L),
        )
        assertNull(
            diag.recordResult(0, "touch", injected = true, hasSetDisplayId = true, eventDisplay = null, nowMs = 200L),
        )
        assertEquals(
            "inject display=5 touch ok",
            diag.recordResult(5, "touch", injected = true, hasSetDisplayId = true, eventDisplay = 5, nowMs = 300L),
        )
    }

    @Test
    fun logsFalseReturnAndRateLimitsRepeats() {
        val diag = InputDiag(repeatFailureMs = 1_000L)
        val first = diag.recordResult(5, "touch", injected = false, hasSetDisplayId = true, eventDisplay = 5, nowMs = 100L)
        assertEquals("inject display=5 touch returned false (setDisplayId=true, eventDisplay=5)", first)
        assertNull(
            diag.recordResult(5, "touch", injected = false, hasSetDisplayId = true, eventDisplay = 5, nowMs = 500L),
        )
        assertNotNull(
            diag.recordResult(5, "touch", injected = false, hasSetDisplayId = true, eventDisplay = 5, nowMs = 1_200L),
        )
    }

    @Test
    fun logsDisplayIdMismatchEvenWhenInjectReturnsTrue() {
        val diag = InputDiag(repeatFailureMs = 1_000L)
        val line = diag.recordResult(5, "touch", injected = true, hasSetDisplayId = true, eventDisplay = 0, nowMs = 100L)
        assertEquals("inject display=5 touch ok, but setDisplayId=true eventDisplay=0", line)
    }

    @Test
    fun unwrapsInvocationTargetExceptionAndLogsCause() {
        val diag = InputDiag(repeatFailureMs = 1_000L)
        val wrapped = InvocationTargetException(SecurityException("INJECT_EVENTS denied"))
        val line = diag.recordFailure(5, "key", wrapped, nowMs = 100L)
        assertTrue(line != null && line.contains("display=5 key threw SecurityException: INJECT_EVENTS denied"))
        assertNull(diag.recordFailure(5, "key", wrapped, nowMs = 500L))
        assertNotNull(diag.recordFailure(5, "key", wrapped, nowMs = 1_200L))
    }

    @Test
    fun logsRecoveryAfterFailure() {
        val diag = InputDiag(repeatFailureMs = 1_000L)
        assertNotNull(diag.recordResult(5, "touch", injected = false, hasSetDisplayId = true, eventDisplay = 5, nowMs = 100L))
        assertEquals(
            "inject display=5 touch ok",
            diag.recordResult(5, "touch", injected = true, hasSetDisplayId = true, eventDisplay = 5, nowMs = 200L),
        )
    }
}
