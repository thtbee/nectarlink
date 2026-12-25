// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

/**
 * Who keeps the phone awake on the network ([NetworkAwake]), and until when.
 * Each holder counts once however often it renews, lets go with [release],
 * and lets go by itself when its time runs out, so one that never says it's
 * done can't keep the radio on for ever. Times are milliseconds on one clock
 * (elapsedRealtime in the app).
 */
internal class AwakeHolds {
    private val until = HashMap<String, Long>()

    /** [key] holds until [now] + [forMs]; holding again renews it. */
    fun hold(key: String, now: Long, forMs: Long) {
        until[key] = now + forMs.coerceAtLeast(0)
    }

    /** Whether [key] holds, its time not run out by [now]. */
    fun holds(key: String, now: Long): Boolean = until[key]?.let { it > now } == true

    fun release(key: String) {
        until.remove(key)
    }

    /** Every holder whose key [matches] lets go. */
    fun releaseAll(matches: (String) -> Boolean) {
        until.keys.removeAll(matches)
    }

    /** Lets go of the holds whose time ran out by [now]; returns whether any are left. */
    fun prune(now: Long): Boolean {
        until.values.removeAll { it <= now }
        return until.isNotEmpty()
    }

    /** When the first hold runs out, to look again then; null with none. */
    fun nextExpiry(): Long? = until.values.minOrNull()

    /** When the last hold runs out; null with none. */
    fun lastExpiry(): Long? = until.values.maxOrNull()

    val size: Int get() = until.size
}
