// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/**
 * Updates that wait to be sent, at most one for each key: a newer one goes into
 * the one that waits (with [merge]) rather than behind it, so a stalled link
 * isn't followed by everything that was on its way. [settle] keeps order with
 * what isn't an update of the same thing: updates after it wait on their own.
 */
internal class WaitingUpdates<T>(private val merge: (earlier: T, later: T) -> T = { _, later -> later }) {
    /** One place in the queue, holding what's sent when its turn comes. */
    inner class Place internal constructor(private val key: String, private var value: T) {
        /** What to send now; an update after this needs a place of its own. */
        fun take(): T = synchronized(places) {
            if (places[key] === this) places.remove(key)
            value
        }

        internal fun add(later: T) {
            value = merge(value, later)
        }
    }

    private val places = HashMap<String, Place>()

    /** Adds [value] for [key]: a place to queue, or null when it went into one that waits. */
    fun add(key: String, value: T): Place? = synchronized(places) {
        val waiting = places[key]
        if (waiting != null) {
            waiting.add(value)
            null
        } else {
            Place(key, value).also { places[key] = it }
        }
    }

    /** What waits stays as it is: for [key], or for every key. */
    fun settle(key: String? = null) {
        synchronized(places) {
            if (key != null) places.remove(key) else places.clear()
        }
    }
}
