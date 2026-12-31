// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/**
 * Values shown before the other side took them, and what to go back to when it doesn't. Two quick
 * taps that both fail go back to what was there before the first: the second one began with a
 * value that was never true.
 */
internal class TriedValues<T : Any> {
    private class Tries<T>(var real: T?, var open: Int)

    private val tries = HashMap<String, Tries<T>>()

    /** Another value is shown for [key], in the place of [shown]. */
    fun begin(key: String, shown: T?) {
        synchronized(tries) { tries.getOrPut(key) { Tries(shown, 0) }.open++ }
    }

    /** The other side took [value]. */
    fun took(key: String, value: T) {
        end(key) { it.real = value }
    }

    /** It didn't take one: the value to show again, or null while a later one is on its way. */
    fun failed(key: String): T? = end(key) {}

    /** None that's on its way will be answered. */
    fun clear() = synchronized(tries) { tries.clear() }

    private fun end(key: String, change: (Tries<T>) -> Unit): T? = synchronized(tries) {
        val all = tries[key] ?: return@synchronized null
        change(all)
        all.open--
        if (all.open > 0) return@synchronized null
        tries.remove(key)
        all.real
    }
}
