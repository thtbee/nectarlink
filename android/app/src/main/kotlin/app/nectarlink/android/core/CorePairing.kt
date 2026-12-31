// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.net.wifi.WifiManager
import android.util.Log
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.PairingFailure
import app.nectarlink.core.PairingUnreached
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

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

    /** The last try, to start it again without scanning; null once it's over. */
    @Volatile private var lastTry: (() -> Unit)? = null

    /** Held while a code is made or ended, so [CoreState.pairingCode] is always the core's. */
    private val codeLock = Mutex()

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
     * Pairs with the device of a link opened from outside the app (which may have
     * launched it, so the core may still be starting). Any page or app can send one,
     * so both devices show a code to compare, as nearby pairing does.
     */
    fun joinFromOutside(link: String) {
        lastTry = { joinFromOutside(link) }
        host.scope.launch {
            host.awaitStart()
            host.command {
                host.updateState { it.copy(pairing = PairingState.Joining) }
                try {
                    it.pairingJoinCompared(link)
                } catch (e: NectarlinkException) {
                    // Once the code was shown, the reason comes as an event.
                    val failed = PairingState.Failed(joinFailure(e))
                    host.updateState { s -> if (s.pairing == PairingState.Joining) s.copy(pairing = failed) else s }
                }
            }
        }
    }

    private fun joinFailure(e: NectarlinkException): PairingFailure = when (e) {
        is NectarlinkException.InvalidPairingLink -> PairingFailure.Other("not a NectarLink code")
        is NectarlinkException.Denied -> PairingFailure.Rejected
        is NectarlinkException.Declined -> PairingFailure.Declined
        else -> PairingFailure.Unreachable
    }

    /** Pairs with the PC whose QR code was scanned. */
    fun joinWithLink(link: String) {
        lastTry = { joinWithLink(link) }
        host.command {
            host.updateState { it.copy(pairing = PairingState.Joining) }
            try {
                it.pairingJoin(link)
            } catch (e: NectarlinkException) {
                val failed = joinFailure(e)
                host.updateState { s -> s.copy(pairing = s.pairing.afterFailedJoin(failed)) }
            }
        }
    }

    /**
     * Starts the last try again after the PC couldn't be reached: the code scanned
     * then is still the one on the PC, unless it was renewed meanwhile.
     */
    fun tryAgain() {
        lastTry?.invoke() ?: resetPairing()
    }

    /** What the last try that couldn't reach the PC points at. */
    fun unreached(): PairingUnreached? = runCatching { node?.pairingUnreached() }.getOrNull()

    /**
     * The pairing link another phone or tablet scans (this device hosts the pairing, as a
     * PC does), made now if there's none; null if the core can't. Each new one, which ends
     * the one before, is in [CoreState.pairingCode].
     */
    suspend fun pairingLink(): String? {
        host.awaitStart()
        val node = node ?: return null
        return try {
            // In turn with a reset, which would end the code it gives.
            withContext(discoveryPace) {
                codeLock.withLock { host.state.value.pairingCode ?: makeCode(node) }
            }
        } catch (e: NectarlinkException) {
            host.message(host.describe(e))
            null
        }
    }

    private suspend fun makeCode(node: NectarlinkNode): String {
        val link = node.pairingStartQr()
        host.updateState { it.copy(pairingCode = link) }
        return link
    }

    private suspend fun endCode(node: NectarlinkNode) = codeLock.withLock {
        host.updateState { it.copy(pairingCode = null) }
        runCatching { node.pairingCancel() }
    }

    /** Pairs with a nearby PC that shows its pairing screen. */
    fun pairNearby(peer: String) {
        lastTry = { pairNearby(peer) }
        host.command {
            host.updateState { it.copy(pairing = PairingState.Connecting(peer)) }
            try {
                it.pairingStartNearby(peer)
            } catch (e: NectarlinkException) {
                host.updateState { s ->
                    if (s.pairing is PairingState.Connecting) s.copy(pairing = PairingState.Failed(PairingFailure.Unreachable)) else s
                }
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
            val sent = runCatching { node?.pairingAnswer(comparing.peer, comparing.code, matches) != null }
                .getOrDefault(false)
            if (matches && !sent) {
                val failed = PairingState.Failed(PairingFailure.Other("the answer didn't reach the core"))
                host.updateState { s -> if (s.pairing is PairingState.Confirmed) s.copy(pairing = failed) else s }
            }
        }
    }

    /** Shows the code of the device that asked to pair. */
    fun compareAsk() = host.updateState {
        val ask = it.pairingAsk ?: return@updateState it
        it.copy(pairing = PairingState.Comparing(ask.peer, ask.code, ask.name, ask.kind), pairingAsk = null)
    }

    /** Turns the device that asked to pair down; the pairing screen goes on as it was. */
    fun ignoreAsk() {
        val ask = host.state.value.pairingAsk ?: return
        host.updateState { if (it.pairingAsk == ask) it.copy(pairingAsk = null) else it }
        host.scope.launch(Dispatchers.IO) { runCatching { node?.pairingIgnore(ask.peer, ask.code) } }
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
            codeLock.withLock {
                runCatching { makeCode(node) }.onFailure { e ->
                    Log.w(TAG, "can't accept pairing", e)
                    host.updateState { it.copy(pairingCode = null) }
                }
            }
        } else if (!host.state.value.pairing.goesOnOffScreen()) {
            // Left in the middle of a pairing, the screen comes back to it; otherwise stop accepting.
            host.updateState { it.copy(pairingAsk = null) }
            endCode(node)
        }
    }

    /**
     * Back to the start of pairing. The core stops accepting with it, so a pairing
     * screen that stays open (after Cancel, or Try again) starts that once more.
     */
    fun resetPairing() {
        lastTry = null
        host.updateState { it.copy(pairing = PairingState.Idle, pairingAsk = null) }
        // In turn with the screen's opening and closing: one closing after this has the last word.
        host.scope.launch(discoveryPace) {
            node?.let { endCode(it) }
            if (screenOpen) acceptPairing(true)
        }
    }

    /** The run stopped: the pairing screen's multicast lock goes with it. */
    fun releaseMulticast() {
        multicast?.runCatching { if (isHeld) release() }
    }

    private companion object {
        const val TAG = "Nectarlink"
    }
}

/**
 * Whether the pairing goes on while its screen is off screen: from reaching the other
 * device, which can send people to Android's Wi-Fi settings, to its answer. Cancel and
 * Back still end it ([CorePairing.resetPairing]).
 */
internal fun PairingState.goesOnOffScreen(): Boolean = when (this) {
    PairingState.Joining, is PairingState.Connecting, is PairingState.Comparing, is PairingState.Confirmed -> true
    PairingState.Idle, is PairingState.Paired, is PairingState.Failed -> false
}

/**
 * The pairing after a join with a scanned code ended in [failure]. The core's event may
 * have come first and says more (the PC's code already ended, say), and after Cancel
 * nothing failed: only a join still going fails here.
 */
internal fun PairingState.afterFailedJoin(failure: PairingFailure): PairingState =
    if (this == PairingState.Joining) PairingState.Failed(failure) else this
