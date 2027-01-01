// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.pairing

import app.nectarlink.android.R
import app.nectarlink.android.core.NetworkBlock
import app.nectarlink.core.PairingUnreached
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingTroubleTest {
    @Test
    fun eachReasonHasItsOwnWords() {
        val texts = PairingUnreached.entries.map(::unreachedText)
        assertEquals(PairingUnreached.entries.size, texts.toSet().size)
        assertFalse(R.string.pair_failed_unreachable in texts)
        assertEquals(R.string.pair_failed_unreachable, unreachedText(null))
    }

    @Test
    fun aBlockedNetworkIsNeverBlamedOnThePc() {
        assertEquals(R.string.pair_blocked_vpn, blockedText(NetworkBlock.VPN))
        assertEquals(R.string.network_permission_off, blockedText(NetworkBlock.PERMISSION))
    }

    @Test
    fun wifiSettingsAreOfferedOnlyWhereTheyHelp() {
        assertTrue(wifiHelps(PairingUnreached.NO_NETWORK))
        assertTrue(wifiHelps(PairingUnreached.OTHER_NETWORK))
        assertFalse(wifiHelps(PairingUnreached.SHUT_OUT))
        assertFalse(wifiHelps(PairingUnreached.NO_ANSWER))
        assertFalse(wifiHelps(null))
    }
}
