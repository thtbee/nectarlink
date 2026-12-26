// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    @Test
    fun appWindowRefusalAlwaysTellsThePcEvenWhenAssistIsRunning() {
        val refusal = InputRefusal()
        // On the phone's own screen, Assist takes over silently (#1288).
        assertFalse(refusal.shouldNotifyPc(assistRunning = true, appWindow = false))
        assertTrue(refusal.shouldNotifyPc(assistRunning = false, appWindow = false))
        // App windows have no Assist fallback: the PC must be told either way (#1509).
        assertTrue(refusal.shouldNotifyPc(assistRunning = true, appWindow = true))
        assertTrue(refusal.shouldNotifyPc(assistRunning = false, appWindow = true))
    }

    @Test
    fun appWindowOpenedAfterEarlierRefusalTellsItsPcOnce() {
        val refusal = InputRefusal()
        // Not refused yet: nothing to tell.
        assertFalse(refusal.notifyBlockedAppWindow("pc-1", 1u))

        // Full-screen mirroring hit BLOCKED earlier.
        refusal.blocked()
        assertTrue(refusal.notifyBlockedAppWindow("pc-1", 1u))
        // Second event on the same window does not spam the notice.
        assertFalse(refusal.notifyBlockedAppWindow("pc-1", 1u))
        // Another app window gets its own notice once.
        assertTrue(refusal.notifyBlockedAppWindow("pc-1", 2u))

        // Closing the window lets a later window on the same session be told anew.
        refusal.forgetWindow("pc-1", 1u)
        assertTrue(refusal.notifyBlockedAppWindow("pc-1", 1u))

        // A fresh helper clears the refusal and per-window state.
        refusal.helperStarted()
        assertFalse(refusal.notifyBlockedAppWindow("pc-1", 1u))
    }

    @Test
    fun markAppWindowNotifiedDeduplicatesAgainstLaterInput() {
        val refusal = InputRefusal()
        refusal.blocked()
        assertTrue(refusal.markAppWindowNotified("pc-1", 3u))
        assertFalse(refusal.markAppWindowNotified("pc-1", 3u))
        assertFalse(refusal.notifyBlockedAppWindow("pc-1", 3u))
    }
}
