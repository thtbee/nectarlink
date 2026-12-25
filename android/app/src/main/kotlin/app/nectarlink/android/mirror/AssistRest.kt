// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * When Assist rests (#1420): with no PC typing or tapping through it for
 * [afterMs], it stops asking Android for window changes, which it only needs to
 * forget what it typed. The accessibility service itself stays on: turning it off
 * would cost the user the permission. Main thread only.
 */
internal class AssistRest(private val afterMs: Long = AFTER_MS) {
    private var usedAt = 0L

    /** Whether Assist listens to window changes. */
    var awake = false
        private set

    /** A PC used it at [now]; true when it has to start listening. */
    fun used(now: Long): Boolean {
        usedAt = now
        if (awake) return false
        awake = true
        return true
    }

    /**
     * How long until it's worth asking again whether to rest, or null: it rests now.
     * Never while a password typed from the PC is still kept ([holding]).
     */
    fun restIn(now: Long, holding: Boolean): Long? {
        val left = usedAt + afterMs - now
        if (left > 0) return left
        if (holding) return afterMs
        awake = false
        return null
    }

    companion object {
        const val AFTER_MS = 30_000L
    }
}
