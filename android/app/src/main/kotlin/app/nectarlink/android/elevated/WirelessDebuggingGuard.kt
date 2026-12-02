// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

/**
 * When Elevated may turn Wireless debugging on by itself (Discussion #922).
 *
 * On a network Android hasn't been told to always allow, turning it on brings
 * up "Allow wireless debugging on this network?". Turning it on everywhere,
 * and again a few seconds after each Cancel, kept that prompt coming back. So:
 *
 * - It only turns it on where Elevated has started over it before, told apart
 *   by [app.nectarlink.android.core.ReconnectPolicy.fingerprint]. Until it has
 *   worked anywhere, any network may be tried once, so phones set up before
 *   this keep working.
 * - Cancel on the prompt, or switching it off by hand, is a no for that
 *   network, for [DECLINE_MS] or until the user turns it on there themselves
 *   or taps Try again.
 * - Its own write is not taken as the user turning it on, so it doesn't reset
 *   the retry backoff.
 * - Never with Developer options off.
 *
 * Holds no Android types, so the decisions are unit-tested.
 */
internal class WirelessDebuggingGuard(
    private val store: Store,
    private val now: () -> Long = System::currentTimeMillis,
) {
    /** Where what it learns is kept (Elevated's preferences, or memory in tests). */
    interface Store {
        /** Networks where Elevated started over Wireless debugging, oldest first. */
        var approved: List<String>

        /** Networks where the user said no, with when (ms since the epoch). */
        var declined: Map<String, Long>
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

    /** The network where the user tapped Try again: it may be turned on there once more. */
    @Volatile private var userAsked: String? = null

    /**
     * Whether Elevated may turn it on now, on [network] (null when the phone
     * isn't on a Wi-Fi network it can tell apart).
     */
    fun mayTurnOn(turnsOn: Boolean, canWrite: Boolean, developerOptions: Boolean, network: String?): Boolean {
        if (!turnsOn || !canWrite || !developerOptions || network == null) return false
        if (network == userAsked) return true
        if (isDeclined(network)) return false
        val approved = store.approved
        return approved.isEmpty() || network in approved
    }

    /** Elevated is about to turn it on. */
    fun wroteOn() {
        ownWriteAt = now()
    }

    /** The setting is [on] now, as read when the guard starts watching. */
    fun seen(on: Boolean) {
        lastSeen = on
    }

    /**
     * The setting changed to [on]. [quiet] is true while Elevated is held or
     * paused for a banking app, whose own writes mean nothing here.
     */
    fun onChanged(on: Boolean, quiet: Boolean): Change {
        val was = lastSeen
        lastSeen = on
        if (quiet || was == on) return Change.None
        val sinceOwnWrite = ownWriteAt?.let { now() - it }
        return if (on) {
            if (sinceOwnWrite != null && sinceOwnWrite in 0 until OWN_WRITE_MS) Change.None else Change.TurnedOn
        } else {
            // Android also turns it off when the Wi-Fi changes; [confirmDecline]
            // looks again once the network has settled.
            Change.MaybeDeclined
        }
    }

    /**
     * A moment after it went off: whether that was the user saying no, and if
     * so, remembers it. Not when the phone left or changed networks meanwhile
     * ([networkThen] when it went off, [networkNow] now), nor when it came
     * back on. While the helper ran ([wasRunning]) only with Developer options
     * off, or soon after Elevated turned it on, since roaming to another
     * access point of the same network turns it off too.
     */
    fun confirmDecline(
        networkThen: String?,
        networkNow: String?,
        stillOff: Boolean,
        wasRunning: Boolean,
        developerOptions: Boolean,
    ): Boolean {
        if (!stillOff || networkNow == null || networkNow != networkThen) return false
        val sinceOwnWrite = ownWriteAt?.let { now() - it }
        val soonAfterOwnWrite = sinceOwnWrite != null && sinceOwnWrite in 0 until DECLINE_WINDOW_MS
        if (wasRunning && developerOptions && !soonAfterOwnWrite) return false
        decline(networkNow)
        return true
    }

    /** Someone else turned it on while on [network]: a yes there again. */
    fun turnedOnBySomeoneElse(network: String?) {
        if (network != null) undecline(network)
    }

    /** The user tapped Try again on [network]: it may be turned on there once more. */
    fun userAsked(network: String?) {
        userAsked = network
        if (network != null) undecline(network)
    }

    /** Elevated started over Wireless debugging on [network]: it may turn it on there from now on. */
    @Synchronized
    fun worked(network: String?) {
        if (network == null) return
        if (userAsked == network) userAsked = null
        undecline(network)
        val approved = store.approved
        if (approved.lastOrNull() == network) return
        store.approved = (approved.filter { it != network } + network).takeLast(MAX_APPROVED)
    }

    @Synchronized
    private fun decline(network: String) {
        if (userAsked == network) userAsked = null
        val at = now()
        store.declined = store.declined.filterValues { at - it in 0 until DECLINE_MS } + (network to at)
    }

    @Synchronized
    private fun undecline(network: String) {
        val declined = store.declined
        if (network in declined) store.declined = declined - network
    }

    private fun isDeclined(network: String): Boolean {
        val at = store.declined[network] ?: return false
        return now() - at in 0 until DECLINE_MS
    }

    companion object {
        /** A change this soon after Elevated turned it on is Elevated's own. */
        const val OWN_WRITE_MS = 10_000L

        /** Switched off this soon after Elevated turned it on, it's a no even while the helper ran. */
        const val DECLINE_WINDOW_MS = 2 * 60_000L

        /** How long a no lasts, unless the user turns it on there or taps Try again first. */
        const val DECLINE_MS = 24 * 60 * 60_000L

        const val MAX_APPROVED = 30

        /** [Store.declined] as kept in preferences: `network=ms` joined with commas. */
        fun encodeDeclined(declined: Map<String, Long>): String =
            declined.entries.joinToString(",") { (network, at) -> "$network=$at" }

        fun decodeDeclined(text: String?): Map<String, Long> =
            text.orEmpty().split(',').mapNotNull { entry ->
                val (network, at) = entry.split('=', limit = 2).takeIf { it.size == 2 } ?: return@mapNotNull null
                val ms = at.toLongOrNull() ?: return@mapNotNull null
                network.takeIf { it.isNotEmpty() }?.let { it to ms }
            }.toMap()
    }
}
