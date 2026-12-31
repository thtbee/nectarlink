// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.system.ErrnoException
import android.system.OsConstants
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowNetwork
import org.robolectric.shadows.ShadowNetworkCapabilities

/** A network Android keeps from the app is told from a phone that's on none. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class NetworkBlockTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = shadowOf(app.getSystemService(ConnectivityManager::class.java))

    @Before
    fun noNetworks() {
        manager.clearAllNetworks()
        manager.setDefaultNetworkActive(false)
    }

    private fun network(transport: Int, vararg capabilities: Int) {
        val network = ShadowNetwork.newInstance(100 + transport)
        val has = shadowOf(ShadowNetworkCapabilities.newInstance())
        has.clearCapabilities()
        has.addTransportType(transport)
        capabilities.forEach { has.addCapability(it) }
        manager.addNetwork(network, null)
        manager.setNetworkCapabilities(network, has.addTransportType(transport))
    }

    private val ordinary = intArrayOf(
        NetworkCapabilities.NET_CAPABILITY_INTERNET,
        NetworkCapabilities.NET_CAPABILITY_NOT_RESTRICTED,
        NetworkCapabilities.NET_CAPABILITY_TRUSTED,
        NetworkCapabilities.NET_CAPABILITY_NOT_VPN,
    )

    @Test
    fun `Wi-Fi the app isn't given is blocked`() {
        network(NetworkCapabilities.TRANSPORT_WIFI, *ordinary)
        assertTrue(NetworkBlock.noNetworkGiven(app))
    }

    @Test
    fun `no network, or only mobile data, isn't a block`() {
        assertFalse(NetworkBlock.noNetworkGiven(app))
        network(NetworkCapabilities.TRANSPORT_CELLULAR, *ordinary)
        assertFalse(NetworkBlock.noNetworkGiven(app))
    }

    @Test
    fun `the phone's own hotspot isn't a block`() {
        network(
            NetworkCapabilities.TRANSPORT_WIFI,
            NetworkCapabilities.NET_CAPABILITY_NOT_RESTRICTED,
            NetworkCapabilities.NET_CAPABILITY_TRUSTED,
            NetworkCapabilities.NET_CAPABILITY_NOT_VPN,
        )
        assertFalse(NetworkBlock.noNetworkGiven(app))
    }

    @Test
    fun `only a socket that isn't allowed means the permission is off`() {
        assertTrue(NetworkBlock.refusedBy { throw ErrnoException("socket", OsConstants.EPERM) })
        assertTrue(NetworkBlock.refusedBy { throw ErrnoException("socket", OsConstants.EACCES) })
        assertFalse(NetworkBlock.refusedBy { throw ErrnoException("socket", OsConstants.EMFILE) })
        assertFalse(NetworkBlock.refusedBy { error("something else") })
        assertFalse(NetworkBlock.refusedBy { })
    }
}
