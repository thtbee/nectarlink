// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wifi

import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiOffer
import app.nectarlink.core.WifiOfferFailure
import app.nectarlink.core.WifiShareEnd
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update

/** The core's switch for sharing Wi-Fi networks with a device, either way. On until turned off. */
internal const val WIFI_SHARE_TOGGLE = "wifi_share"

/** The capability-matrix feature: both apps can, and the switch is on on both. */
internal const val WIFI_SHARE_FEATURE = "device.wifi_share"

/** Where giving a PC a network stands. The password is in none of these. */
internal sealed interface WifiSend {
    /** Which network, by its name as it's safe to show. */
    val network: String

    /** On its way as [offer], or on the PC's screen; good to take back either way. */
    data class Offered(override val network: String, val offer: String) : WifiSend

    data class Ended(override val network: String, val end: WifiShareEnd) : WifiSend

    data class Refused(override val network: String, val why: WifiOfferFailure) : WifiSend
}

/**
 * Wi-Fi networks on their way between this phone and its PCs (#1781, docs/protocol/wifi.md):
 * one to each PC at a time, and one from each. In memory only, and never logged.
 */
internal object WifiSharing {
    private val _sends = MutableStateFlow<Map<String, WifiSend>>(emptyMap())

    /** What goes to each PC, by its ID. */
    val sends: StateFlow<Map<String, WifiSend>> = _sends.asStateFlow()

    /** What each PC offers this phone, by its ID, until it's answered. */
    private val offers = MutableStateFlow<Map<String, WifiOffer>>(emptyMap())

    private val _open = MutableStateFlow<String?>(null)

    /** The PC whose share page to open, asked from Home. */
    val open: StateFlow<String?> = _open.asStateFlow()

    fun requestOpen(pcId: String) {
        _open.value = pcId
    }

    fun opened() {
        _open.value = null
    }

    fun offering(pcId: String, network: WifiNetwork, offer: String) =
        _sends.update { it + (pcId to WifiSend.Offered(network.name, offer)) }

    fun refused(pcId: String, offer: String, why: WifiOfferFailure) = change(pcId, offer) { WifiSend.Refused(it, why) }

    fun ended(pcId: String, offer: String, end: WifiShareEnd) = change(pcId, offer) { WifiSend.Ended(it, end) }

    /** Moves [offer] on, if it's still the one that goes to [pcId]. */
    private fun change(pcId: String, offer: String, next: (network: String) -> WifiSend) = _sends.update { sends ->
        val now = sends[pcId]
        if (now is WifiSend.Offered && now.offer == offer) sends + (pcId to next(now.network)) else sends
    }

    /** The user is done with it, or cancels it. Gives the offer to take back, if one waits. */
    fun clear(pcId: String): String? {
        val before = _sends.value[pcId]
        _sends.update { it - pcId }
        return (before as? WifiSend.Offered)?.offer
    }

    fun offered(pcId: String, offer: WifiOffer) = offers.update { it + (pcId to offer) }

    /** Whether an offer from [pcId] waits for an answer. */
    fun waits(pcId: String): Boolean = pcId in offers.value

    /** [pcId]'s offer [id] while it waits for an answer. */
    fun waiting(pcId: String, id: String): WifiOffer? = offers.value[pcId]?.takeIf { it.id == id }

    /** Returns once [pcId]'s offer [id] was answered, or is over. */
    suspend fun untilOver(pcId: String, id: String) {
        offers.first { it[pcId]?.id != id }
    }

    /**
     * Takes [pcId]'s offer [id] to answer it: only the first of two taps gets it, and a tap
     * meant for one offer never answers the next.
     */
    fun takeOffer(pcId: String, id: String): WifiOffer? {
        while (true) {
            val before = offers.value
            val offer = before[pcId]?.takeIf { it.id == id } ?: return null
            if (offers.compareAndSet(before, before - pcId)) return offer
        }
    }
}
