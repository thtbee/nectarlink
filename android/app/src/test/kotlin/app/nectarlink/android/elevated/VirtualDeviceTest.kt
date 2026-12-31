// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

/** What NectarLink asks of the virtual device that owns an app window's display. */
class VirtualDeviceTest {
    /** Stands in for `VirtualDeviceParams.Builder`. */
    @Suppress("unused")
    class Builder {
        val asked = mutableListOf<String>()

        fun setName(name: String) = apply { asked += "name $name" }
        fun setLockState(state: Int) = apply { asked += "lock $state" }
        fun setDevicePolicy(type: Int, policy: Int) = apply { asked += "policy $type=$policy" }
    }

    @Test
    fun itsAppsHaveNoCardsInTheRecentApps() {
        // POLICY_TYPE_RECENTS = DEVICE_POLICY_CUSTOM.
        val builder = Builder().also { VirtualDevice.configure(it, hideCards = true) }
        assertEquals(listOf("name Nectarlink", "lock 1", "policy 2=1"), builder.asked)
    }

    @Test
    fun withoutThePolicyItsTheDeviceItWas() {
        val builder = Builder().also { VirtualDevice.configure(it, hideCards = false) }
        assertEquals(listOf("name Nectarlink", "lock 1"), builder.asked)
    }

    @Test
    fun thePolicyIsAskedForFirstAndOnlyOnceWhenTaken() {
        val tried = mutableListOf<Boolean>()
        assertEquals("device", VirtualDevice.hidingCardsIfPossible { tried += it; "device" })
        assertEquals(listOf(true), tried)
    }

    @Test
    fun aPhoneThatRefusesThePolicyStillGetsItsDevice() {
        val device = VirtualDevice.hidingCardsIfPossible { if (it) throw SecurityException("no") else "device" }
        assertEquals("device", device)
    }

    @Test
    fun aPhoneThatRefusesTheDeviceGetsNone() {
        assertThrows(SecurityException::class.java) {
            VirtualDevice.hidingCardsIfPossible<String> { throw SecurityException("no") }
        }
    }
}
