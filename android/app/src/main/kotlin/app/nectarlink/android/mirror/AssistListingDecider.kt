// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    /**
     * How long it stays listed after the user comes back to NectarLink with
     * Assist still off, or leaves it again after that: they may be on their
     * way back to Android's settings, as Samsung's restricted settings send
     * them through App info and back (#892). Never past [SETUP_WINDOW_MS].
     */
    const val RETURN_WINDOW_MS = 2 * 60_000L

    /** How long NectarLink waits for Android to list the service again before putting it back on gives up. */
    const val LIST_WAIT_MS = 10_000L

    /** How often it looks while it waits. */
    const val LIST_POLL_MS = 100L

    /** How long opening Android's accessibility settings waits for Android to list Assist first (#892). */
    const val SETUP_WAIT_MS = 2_000L

    /** How often opening settings checks whether Android lists Assist yet. */
    const val SETUP_POLL_MS = 50L

    /**
     * Whether the user started turning Assist on at [setupAtMs] (0: they
     * didn't) and may still be on the way at [nowMs]. [backAtMs]: when they
     * last came back to NectarLink, or left it again, on the way (0: not yet).
     */
    fun settingUp(setupAtMs: Long, nowMs: Long, backAtMs: Long = 0L): Boolean =
        setupAtMs > 0 && nowMs >= setupAtMs && nowMs < tripEnd(setupAtMs, backAtMs)

    /** When a trip that started at [setupAtMs] stops keeping it listed; [backAtMs] as for [settingUp]. */
    fun tripEnd(setupAtMs: Long, backAtMs: Long): Long {
        val end = setupAtMs + SETUP_WINDOW_MS
        return if (backAtMs >= setupAtMs && backAtMs > 0) minOf(end, backAtMs + RETURN_WINDOW_MS) else end
    }

    /**
     * [turnedOn]: the service is in Android's enabled accessibility services,
     * null when that couldn't be read. Assist on demand and Pause for banking
     * apps take it out of that list while they keep Assist off, so it's hidden
     * then too, and they list it again before putting it back.
     * [settingUp]: the user is on the way to turn it on in Android's settings,
     * which only show a listed service. [waiting]: NectarLink waits for
     * Android to list it, to put it back on. [neverRuns]: a system that
     * doesn't run accessibility services at all (HarmonyOS 5 and later),
     * where the listing is how NectarLink tells, so it stays. [play]: the
     * Play build, which never hides it. Hiding it is for banking apps that
     * refuse an app from outside the Play Store, which a Play install isn't,
     * and Play's own review must find it in Android's settings.
     * [alwaysListed]: the user turned the hiding off (#892).
     */
    fun decide(
        turnedOn: Boolean?,
        settingUp: Boolean,
        waiting: Boolean,
        neverRuns: Boolean,
        play: Boolean,
        alwaysListed: Boolean = false,
    ): Listing = when {
        play -> Listing.SHOW
        neverRuns -> Listing.SHOW
        alwaysListed -> Listing.SHOW
        turnedOn == null -> Listing.LEAVE
        turnedOn || settingUp || waiting -> Listing.SHOW
        else -> Listing.HIDE
    }

    /**
     * Whether the service can go into the enabled services now. Android's
     * accessibility manager drops a name from that setting if it doesn't list
     * the service yet, and it lists a component enabled again only a moment
     * later, once the package change reaches it. So both: the component is
     * enabled, and the manager says it's installed ([androidLists], null when
     * that couldn't be read).
     */
    fun readyToWrite(componentEnabled: Boolean, androidLists: Boolean?): Boolean =
        componentEnabled && androidLists == true

    enum class Wait {
        /** Android lists it: put it back on. */
        WRITE,

        /** Look again in [LIST_POLL_MS]. */
        KEEP_WAITING,

        /** [LIST_WAIT_MS] passed: give up, and hide it again unless it's on. */
        GIVE_UP,
    }

    /** One look while waiting for Android to list it: [ready] from [readyToWrite], until [deadlineMs]. */
    fun waitStep(ready: Boolean, nowMs: Long, deadlineMs: Long): Wait = when {
        ready -> Wait.WRITE
        nowMs >= deadlineMs -> Wait.GIVE_UP
        else -> Wait.KEEP_WAITING
    }
}
