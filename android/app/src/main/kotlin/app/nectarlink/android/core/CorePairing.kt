// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import android.net.wifi.WifiManager
import android.util.Log
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.PairingFailure
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * [Core]'s pairing: joining with a scanned link, a link for another device to scan,
 * pairing with a nearby PC, comparing the code, and accepting pairing while the
 * pairing screen is open.
 *
 * Holds no node: each step asks [host] for the running one. An answer to the code
 * given while no node runs never reaches a core, so the screen says so instead of
 * waiting for a result that won't come. The pairing screen's multicast lock is let
 * go when a run stops ([releaseMulticast]).
 */
internal class CorePairing(
    private val host: CoreHost,
    /**
     * One at a time, so a quick open and close can't land out of order. Shared with
     * Core's screen-on changes, which it orders the same way.
     */
    private val discoveryPace: CoroutineDispatcher,
) {
    private val node: NectarlinkNode? get() = host.node

    /** Whether the pairing screen is open. */
    @Volatile var screenOpen = false
        private set

    // Android drops multicast (local discovery) unless a lock is held. The
    // connection service holds one while paired; this one covers pairing.
    private val multicast: WifiManager.MulticastLock? by lazy {
        host.context.getSystemService(WifiManager::class.java)
            ?.createMulticastLock("nectarlink-pairing")
            ?.apply { setReferenceCounted(false) }
    }

    /** Whether the pairing screen's multicast lock is held (tests). */
    internal val multicastHeldForTest: Boolean get() = multicast?.isHeld == true

    /**
     * Pairs with a link that arrived before the core finished starting (the
     * app was launched by opening the link).
     */
    fun joinWhenReady(link: String) {
        host.scope.launch {
            host.awaitStart()
            joinWithLink(link)
        }
    }

    /** Pairs with the PC whose QR code was scanned. */
    fun joinWithLink(link: String) = host.command {
        host.updateState { it.copy(pairing = PairingState.Joining) }
        try {
            it.pairingJoin(link)
        } catch (e: NectarlinkException) {
            val failure = when (e) {
                is NectarlinkException.InvalidPairingLink -> PairingFailure.Other("not a NectarLink code")
                is NectarlinkException.Denied -> PairingFailure.Rejected
                else -> PairingFailure.Unreachable
            }
            host.updateState { s -> s.copy(pairing = PairingState.Failed(failure)) }
        }
    }

    /**
     * A pairing link for another phone or tablet to scan (this device hosts the pairing,
     * as a PC does); null if the core can't make one now.
     */
    suspend fun pairingLink(): String? {
        host.awaitStart()
        val node = node ?: return null
        return try {
            node.pairingStartQr()
        } catch (e: NectarlinkException) {
            host.message(host.describe(e))
            null
        }
    }

    /** Pairs with a nearby PC that shows its pairing screen. */
    fun pairNearby(peer: String) = host.command {
        host.updateState { it.copy(pairing = PairingState.Connecting(peer)) }
        try {
            it.pairingStartNearby(peer)
        } catch (e: NectarlinkException) {
            host.updateState { s ->
                if (s.pairing is PairingState.Connecting) s.copy(pairing = PairingState.Failed(PairingFailure.Unreachable)) else s
            }
        }
    }

    fun confirmCode(matches: Boolean) {
        val comparing = host.state.value.pairing as? PairingState.Comparing ?: return
        host.updateState {
            it.copy(
                pairing = if (matches) PairingState.Confirmed(comparing.peer, comparing.code)
                else PairingState.Failed(PairingFailure.Declined),
            )
        }
        host.scope.launch(Dispatchers.IO) {
            // The result comes as an event; with no answer sent there won't be one.
            val sent = runCatching { node?.pairingConfirm(matches) != null }.getOrDefault(false)
            if (matches && !sent) {
                val failed = PairingState.Failed(PairingFailure.Other("the answer didn't reach the core"))
                host.updateState { s -> if (s.pairing is PairingState.Confirmed) s.copy(pairing = failed) else s }
            }
        }
    }

    /**
     * Keeps local discovery working while the pairing screen is open, and has
     * it ask the network who's there often only then: asking all the time
     * kept the phone awake.
     *
     * While it's open the phone also accepts pairing, as a PC's pairing
     * screen does, so pairing works from either side: picking the PC here,
     * or this phone in the PC's list of nearby devices. Before, the phone
     * refused the PC, which said it couldn't reach the phone.
     */
    fun setPairingScreenOpen(open: Boolean) {
        screenOpen = open
        multicast?.runCatching { if (open) acquire() else release() }
        host.scope.launch(discoveryPace) {
            runCatching { node?.setDiscoveryFast(open) }
            acceptPairing(open)
        }
    }

    /** Starts (or renews) accepting pairing while the pairing screen is open; stops when it closes. */
    suspend fun acceptPairing(open: Boolean) {
        host.awaitStart()
        val node = node ?: return
        if (open) {
            runCatching { node.pairingStartQr() }.onFailure { Log.w(TAG, "can't accept pairing", it) }
        } else if (host.state.value.pairing !is PairingState.Comparing && host.state.value.pairing !is PairingState.Confirmed) {
            // Left mid-comparison, the screen comes back to it; otherwise stop accepting.
            runCatching { node.pairingCancel() }
        }
    }

    fun resetPairing() {
        host.updateState { it.copy(pairing = PairingState.Idle) }
        host.scope.launch(Dispatchers.IO) { runCatching { node?.pairingCancel() } }
    }

    /** The run stopped: the pairing screen's multicast lock goes with it. */
    fun releaseMulticast() {
        multicast?.runCatching { if (isHeld) release() }
    }

    private companion object {
        const val TAG = "Nectarlink"
    }
}
