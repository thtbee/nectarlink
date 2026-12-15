// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

/**
 * Whether the phone refuses the helper's taps and keys. Xiaomi, Redmi and
 * POCO phones refuse them until USB debugging (Security settings) is on, and
 * the helper says so once (`BLOCKED`). Until a helper starts again, the PC's
 * input then goes to Assist when it's on, rather than to a helper whose every
 * tap is dropped (#1288).
 */
internal class InputRefusal {
    @Volatile var refused: Boolean = false
        private set

    /** The helper said the phone refused an event it sent. */
    fun blocked() {
        refused = true
    }

    /** A helper started (or the system service connected): it's worth trying again. */
    fun helperStarted() {
        refused = false
    }

    /** Whether the PC's input still goes to the helper, with Assist [assistRunning] or not. */
    fun toHelper(assistRunning: Boolean): Boolean = !(refused && assistRunning)
}
