// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.security.MessageDigest

/**
 * When Elevated may turn Wireless debugging on by itself (Discussion #922).
 *
 * On a network Android hasn't been told to always allow, turning it on brings
 * up "Allow wireless debugging on this network?". Turning it on everywhere,
 * and again a few seconds after each Cancel, kept that prompt coming back. So:
 *
 * - It only turns it on where Elevated has started over it before. Until it
 *   has worked anywhere, any network may be tried, so phones set up before
 *   this keep working.
 * - Cancel on the prompt, or switching it off by hand, is a no for that
 *   network, until the user turns it on there themselves or taps Try again.
 * - Its own write is not taken as the user turning it on, so it doesn't reset
 *   the retry backoff.
 * - Never with Developer options off.
 *
 * Networks are told apart two ways ([WifiId]). The access point's own ID is
 * what Android keys "Always allow" by, but Android only gives it to apps with
 * location access, which NectarLink doesn't ask for; with it, what's learned
 * is kept ([Store]). Otherwise only the network's
 * [app.nectarlink.android.core.ReconnectPolicy.fingerprint] is known, which
 * two homes can share (192.168.1.0/24 behind 192.168.1.1). Then a network
 * whose fingerprint never worked is never tried, but a matching fingerprint
 * only earns one try each time the phone joins it, and a no counts until the
 * app restarts: neither carries over to another network with the same
 * fingerprint for good.
 *
 * Holds no Android types, so the decisions are unit-tested.
 */
internal class WirelessDebuggingGuard(
    private val store: Store,
    private val now: () -> Long = System::currentTimeMillis,
) {
    /** Where what it learns is kept (Elevated's preferences, or memory in tests). */
    interface Store {
        /**
         * Networks where Elevated started over Wireless debugging, oldest
         * first: fingerprints, and access points as [ACCESS_POINT] IDs.
         */
        var approved: List<String>

        /** Access points where the user said no, with when (ms since the epoch). */
        var declined: Map<String, Long>
    }

    /** A Wi-Fi network as Elevated can tell it apart. */
    data class WifiId(
        /** Subnet, router and DNS domain: two homes can share it. */
        val fingerprint: String,
        /** The access point's own ID ([accessPoint]), when Android gives it. */
        val accessPoint: String? = null,
    ) {
        fun sameNetwork(other: WifiId?): Boolean =
            other != null &&
                other.fingerprint == fingerprint &&
                (other.accessPoint == null || accessPoint == null || other.accessPoint == accessPoint)
    }

    /** What a change of the setting means. */
    enum class Change {
        /** Nothing to do: it didn't change, it was Elevated's own write, or Elevated is held or paused. */
        None,

        /** Someone else turned it on: start now. */
        TurnedOn,

        /** It went off while Elevated wanted it on: check after a moment whether the user said no ([confirmDecline]). */
        MaybeDeclined,
    }

    @Volatile private var lastSeen: Boolean? = null
    @Volatile private var ownWriteAt: Long? = null

    /**
     * Elevated turned it on and hasn't seen it on since. Android or the user
     * can turn it off again before the observer runs, which then reads off
     * twice: this keeps that Cancel from going unseen.
     */
    @Volatile private var pendingOn = false

    /** The network where the user tapped Try again: it may be turned on there once more. */
    @Volatile private var userAsked: String? = null

    /**
     * When it went off and [confirmDecline] hasn't decided yet whether that
     * was a no. Until then nothing turns it on again: a retry in those few
     * seconds would bring the prompt straight back, and leave it on for
     * [confirmDecline] to read, so the Cancel would never count.
     */
    @Volatile private var awaitingSince: Long? = null

    // Until the app restarts: what a fingerprint alone may decide.
    private val workedThisSession = mutableSetOf<String>()
    private val declinedThisSession = mutableSetOf<String>()
    /** Tried since the phone last joined a network. */
    private val triedSinceJoin = mutableSetOf<String>()

    /**
     * Whether Elevated may turn it on now, on [network] (null when the phone
     * isn't on a Wi-Fi network it can tell apart).
     */
    @Synchronized
    fun mayTurnOn(turnsOn: Boolean, canWrite: Boolean, developerOptions: Boolean, network: WifiId?): Boolean {
        if (!turnsOn || !canWrite || !developerOptions || network == null) return false
        if (awaitingSince?.let { now() - it in 0 until AWAIT_MS } == true) return false
        val fingerprint = network.fingerprint
        val accessPoint = network.accessPoint
        if (fingerprint == userAsked) return true
        // A no is the access point's when it's known, else the fingerprint's.
        if (if (accessPoint != null) isDeclined(accessPoint) else fingerprint in declinedThisSession) return false
        val approved = store.approved
        if (accessPoint != null && accessPoint in approved) return true
        if (fingerprint in workedThisSession) return true
        if (fingerprint in triedSinceJoin) return false
        val known = approved.filterNot { it.startsWith(ACCESS_POINT) }
        return known.isEmpty() || fingerprint in known
    }

    /** Elevated is about to turn it on, on [network]. */
    @Synchronized
    fun wroteOn(network: WifiId) {
        ownWriteAt = now()
        pendingOn = true
        triedSinceJoin += network.fingerprint
    }

    /** The phone joined a network (or another): a known fingerprint may be tried once more. */
    @Synchronized
    fun networkChanged() {
        triedSinceJoin.clear()
    }

    /** The setting is [on] now, as read when the guard starts watching. */
    fun seen(on: Boolean) {
        lastSeen = on
    }

    /**
     * The setting changed and reads [on] now. [quiet] is true while Elevated
     * is held or paused for a banking app, whose own writes mean nothing here.
     */
    @Synchronized
    fun onChanged(on: Boolean, quiet: Boolean): Change {
        val was = lastSeen
        val pending = pendingOn
        lastSeen = on
        pendingOn = false
        if (quiet) return Change.None
        if (!on) {
            // Android also turns it off when the Wi-Fi changes; [confirmDecline]
            // looks again once the network has settled.
            if (was == false && !pending) return Change.None
            awaitingSince = now()
            return Change.MaybeDeclined
        }
        if (was == true) return Change.None
        val sinceOwnWrite = ownWriteAt?.let { now() - it }
        return if (sinceOwnWrite != null && sinceOwnWrite in 0 until OWN_WRITE_MS) Change.None else Change.TurnedOn
    }

    /**
     * A moment after it went off: whether that was the user saying no, and if
     * so, remembers it. Not when the phone left or changed networks meanwhile
     * ([networkThen] when it went off, [networkNow] now), nor when it came
     * back on. While the helper ran ([wasRunning]) only with Developer options
     * off, or soon after Elevated turned it on, since roaming to another
     * access point of the same network turns it off too.
     */
    @Synchronized
    fun confirmDecline(
        networkThen: WifiId?,
        networkNow: WifiId?,
        stillOff: Boolean,
        wasRunning: Boolean,
        developerOptions: Boolean,
    ): Boolean {
        awaitingSince = null
        if (!stillOff || networkNow == null || !networkNow.sameNetwork(networkThen)) return false
        val sinceOwnWrite = ownWriteAt?.let { now() - it }
        val soonAfterOwnWrite = sinceOwnWrite != null && sinceOwnWrite in 0 until DECLINE_WINDOW_MS
        if (wasRunning && developerOptions && !soonAfterOwnWrite) return false
        if (userAsked == networkNow.fingerprint) userAsked = null
        val accessPoint = networkNow.accessPoint
        if (accessPoint == null) {
            declinedThisSession += networkNow.fingerprint
        } else {
            val at = now()
            store.declined = store.declined.filterValues { at - it in 0 until DECLINE_MS } + (accessPoint to at)
        }
        return true
    }

    /** Someone else turned it on while on [network]: a yes there again. */
    @Synchronized
    fun turnedOnBySomeoneElse(network: WifiId?) {
        if (network != null) undecline(network)
    }

    /** The user tapped Try again on [network]: it may be turned on there once more. */
    @Synchronized
    fun userAsked(network: WifiId?) {
        userAsked = network?.fingerprint
        if (network != null) undecline(network)
    }

    /** Elevated started over Wireless debugging on [network]: it may turn it on there from now on. */
    @Synchronized
    fun worked(network: WifiId?) {
        pendingOn = false
        awaitingSince = null
        if (network == null) return
        if (userAsked == network.fingerprint) userAsked = null
        undecline(network)
        workedThisSession += network.fingerprint
        val learned = listOfNotNull(network.fingerprint, network.accessPoint)
        val approved = store.approved
        if (approved.takeLast(learned.size) == learned) return
        store.approved = (approved.filterNot { it in learned } + learned).takeLast(MAX_APPROVED)
    }

    private fun undecline(network: WifiId) {
        declinedThisSession -= network.fingerprint
        val accessPoint = network.accessPoint ?: return
        val declined = store.declined
        if (accessPoint in declined) store.declined = declined - accessPoint
    }

    private fun isDeclined(accessPoint: String): Boolean {
        val at = store.declined[accessPoint] ?: return false
        return now() - at in 0 until DECLINE_MS
    }

    companion object {
        /**
         * Longest wait for [confirmDecline] after it went off, should it never
         * run: Elevated checks after a few seconds.
         */
        const val AWAIT_MS = 30_000L

        /** A change this soon after Elevated turned it on is Elevated's own. */
        const val OWN_WRITE_MS = 10_000L

        /** Switched off this soon after Elevated turned it on, it's a no even while the helper ran. */
        const val DECLINE_WINDOW_MS = 2 * 60_000L

        /** How long a no on an access point lasts, unless the user turns it on there or taps Try again first. */
        const val DECLINE_MS = 24 * 60 * 60_000L

        const val MAX_APPROVED = 40

        /** How an access point's ID starts, setting it apart from a fingerprint in [Store.approved]. */
        const val ACCESS_POINT = "ap:"

        /**
         * An access point's ID from its BSSID, or null when Android hid it
         * (`02:00:00:00:00:00` without location access) or there is none.
         * Hashed, so the stored ID isn't the router's hardware address.
         */
        fun accessPoint(bssid: String?): String? {
            val clean = bssid?.trim()?.lowercase() ?: return null
            if (!BSSID.matches(clean) || clean == HIDDEN_BSSID || clean == "00:00:00:00:00:00") return null
            val digest = MessageDigest.getInstance("SHA-256").digest("bssid|$clean".toByteArray())
            return ACCESS_POINT + digest.take(8).joinToString("") { "%02x".format(it) }
        }

        private val BSSID = Regex("[0-9a-f]{2}(:[0-9a-f]{2}){5}")
        private const val HIDDEN_BSSID = "02:00:00:00:00:00"

        /** [Store.declined] as kept in preferences: `id=ms` joined with commas. */
        fun encodeDeclined(declined: Map<String, Long>): String =
            declined.entries.joinToString(",") { (network, at) -> "$network=$at" }

        fun decodeDeclined(text: String?): Map<String, Long> =
            text.orEmpty().split(',').mapNotNull { entry ->
                val (network, at) = entry.split('=', limit = 2).takeIf { it.size == 2 } ?: return@mapNotNull null
                val ms = at.toLongOrNull() ?: return@mapNotNull null
                // Only access points are kept: a fingerprint's no lasts until the app restarts.
                network.takeIf { it.startsWith(ACCESS_POINT) }?.let { it to ms }
            }.toMap()
    }
}
