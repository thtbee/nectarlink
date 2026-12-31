// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/**
 * What this phone holds down on its PCs, on the way to them. It's said again every 100 ms, so
 * while the queue stands still (a PC that answers slowly) the repeats would pile up in it: one
 * that says the same as the last one waiting isn't queued. A change always is, or a quick press
 * and release would cancel each other out.
 */
internal class HoldQueue {
    class Hold internal constructor(
        val pcId: String,
        val keys: List<String>,
        val buttons: List<String>,
        /** Not only the repeat of what was said last. */
        val changed: Boolean,
    ) {
        val isEmpty: Boolean get() = keys.isEmpty() && buttons.isEmpty()

        internal fun says(pcId: String, keys: List<String>, buttons: List<String>) =
            this.pcId == pcId && this.keys == keys && this.buttons == buttons
    }

    private var last: Hold? = null

    /** The last one queued, until it's sent. */
    private var waiting: Hold? = null

    /** What to queue, or null when the last one waiting says the same. */
    @Synchronized
    fun add(pcId: String, keys: List<String>, buttons: List<String>): Hold? {
        if (waiting?.says(pcId, keys, buttons) == true) return null
        // Copies: the caller's list may change while this waits.
        val hold = Hold(pcId, keys.toList(), buttons.toList(), last?.says(pcId, keys, buttons) != true)
        last = hold
        waiting = hold
        return hold
    }

    /** [hold]'s turn came: the next one needs a place of its own. */
    @Synchronized
    fun sending(hold: Hold) {
        if (waiting === hold) waiting = null
    }
}
