// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

/** Whether Android should list [InputService] at all ([AssistListing]); kept apart from Android so it can be tested. */
internal object AssistListingDecider {
    enum class Listing {
        /** Enabled as a component, so Android lists it. */
        SHOW,

        /** Disabled as a component, so other apps don't see it installed. */
        HIDE,

        /** Can't tell what the user chose: left as it is. */
        LEAVE,
    }

    /** How long a trip to Android's accessibility settings keeps it listed, if the user doesn't come back first. */
    const val SETUP_WINDOW_MS = 10 * 60_000L

    /** Whether the user started turning Assist on at [setupAtMs] (0: they didn't) and may still be in Android's settings at [nowMs]. */
    fun settingUp(setupAtMs: Long, nowMs: Long): Boolean =
        setupAtMs > 0 && nowMs >= setupAtMs && nowMs - setupAtMs < SETUP_WINDOW_MS

    /**
     * [turnedOn]: the service is in Android's enabled accessibility services,
     * null when that couldn't be read. Assist on demand and Pause for banking
     * apps take it out of that list while they keep Assist off, so it's hidden
     * then too, and they list it again just before putting it back.
     * [settingUp]: the user is on the way to turn it on in Android's settings,
     * which only show a listed service. [neverRuns]: a system that doesn't run
     * accessibility services at all (HarmonyOS 5 and later), where the listing
     * is how NectarLink tells, so it stays.
     */
    fun decide(turnedOn: Boolean?, settingUp: Boolean, neverRuns: Boolean): Listing = when {
        neverRuns -> Listing.SHOW
        turnedOn == null -> Listing.LEAVE
        turnedOn || settingUp -> Listing.SHOW
        else -> Listing.HIDE
    }
}
