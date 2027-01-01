// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.core.Core.PadAccess
import app.nectarlink.android.core.Core.RemoteAccess
import app.nectarlink.core.Link
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Whether the Gamepad's controller is in the PC, and what the screen says when it isn't. */
@OptIn(ExperimentalCoroutinesApi::class)
class PadConnectionTest {
    @Test
    fun `over Bluetooth alone it says so instead of looking ready`() {
        val wifi = Link.Online(relayed = false, usb = false, rttMs = 5u)
        assertNull(padBlockedBy(wifi))
        assertEquals(PadAccess.OnlyBluetooth, padBlockedBy(wifi.copy(bluetooth = true)))
        assertEquals(PadAccess.Offline, padBlockedBy(Link.Offline(null)))
    }

    @Test
    fun `turned off on the PC in the middle of a game, it says so and goes on once it's back on`() = runTest {
        var onPc = true
        val said = mutableListOf<PadAccess>()
        val job = launch {
            keepPadPluggedIn(
                plugIn = { if (onPc) PadAccess.Allowed else PadAccess.Denied },
                check = { if (onPc) RemoteAccess.Allowed else RemoteAccess.Denied },
                onAccess = { said += it },
            )
        }
        advanceTimeBy(10 * STILL_ALLOWED_MS)
        assertEquals("one plug-in while all is well", listOf(PadAccess.Allowed), said)
        onPc = false
        advanceTimeBy(STILL_ALLOWED_MS + 1)
        assertEquals(PadAccess.Denied, said.last())
        onPc = true
        advanceTimeBy(STILL_ALLOWED_MS)
        assertEquals(PadAccess.Allowed, said.last())
        job.cancel()
    }

    @Test
    fun `a PC that doesn't answer in time is tried again`() = runTest {
        var tries = 0
        val said = mutableListOf<PadAccess>()
        val job = launch {
            keepPadPluggedIn({ if (++tries < 3) PadAccess.Offline else PadAccess.Allowed }, { RemoteAccess.Allowed }, { said += it })
        }
        advanceTimeBy(5_000)
        assertEquals(listOf(PadAccess.Offline, PadAccess.Offline, PadAccess.Allowed), said)
        job.cancel()
    }

    @Test
    fun `a check without an answer doesn't stop the game, and a missing driver ends the asking`() = runTest {
        val said = mutableListOf<PadAccess>()
        val job = launch {
            keepPadPluggedIn({ PadAccess.Allowed }, { RemoteAccess.Offline }, { said += it })
        }
        advanceTimeBy(5 * STILL_ALLOWED_MS)
        assertEquals(listOf(PadAccess.Allowed), said)
        job.cancel()
        runCurrent()
        keepPadPluggedIn({ PadAccess.DriverMissing }, { RemoteAccess.Allowed }, { said += it })
        assertEquals(PadAccess.DriverMissing, said.last())
    }
}
