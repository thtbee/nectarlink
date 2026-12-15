// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** A phone that refuses the helper's taps gets the PC's input through Assist (#1288). */
class InputRefusalTest {
    @Test
    fun inputGoesToTheHelperUntilThePhoneRefusesIt() {
        val refusal = InputRefusal()
        assertTrue(refusal.toHelper(assistRunning = true))
        assertTrue(refusal.toHelper(assistRunning = false))

        refusal.blocked()
        assertTrue(refusal.refused)
        assertFalse("Assist takes it", refusal.toHelper(assistRunning = true))
        // With Assist off there's nowhere else for it to go.
        assertTrue(refusal.toHelper(assistRunning = false))
    }

    @Test
    fun aNewHelperIsTriedAgain() {
        val refusal = InputRefusal()
        refusal.blocked()
        refusal.helperStarted()
        assertFalse(refusal.refused)
        assertTrue(refusal.toHelper(assistRunning = true))
    }
}
