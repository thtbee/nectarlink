// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.OemBrand

/**
 * Decides when [InputService] should hide the phone's on-screen keyboard
 * while a PC is typing into it (#921). Kept apart from Android so every
 * transition can be tested directly.
 *
 * The keyboard stays hidden only while:
 * 1. The user's setting is on (default);
 * 2. [InputService] is connected; and
 * 3. At least one PC has an active typing session or sent typing input
 *    within [idleTimeoutMs].
 *
 * As soon as any of those stops holding (typing ends, mirror closes,
 * pointer leaves, peer disconnects, idle timeout elapses, the setting is
 * turned off, or the service disconnects), [Decision.hidden] returns to
 * `false` so the keyboard is never left hidden.
 */
internal class SoftKeyboardState(
    private val idleTimeoutMs: Long = DEFAULT_IDLE_TIMEOUT_MS,
    enabled: Boolean = true,
) {
    /** What the host should apply right now. */
    data class Decision(
        /** Whether the soft keyboard should currently be hidden (`SHOW_MODE_HIDDEN`). */
        val hidden: Boolean,
        /** Milliseconds until the idle timer should fire, or `null` when no timer is needed. */
        val idleDelayMs: Long?,
    )

    private var enabled: Boolean = enabled
    private var serviceConnected: Boolean = false

    /** Active PCs mapped to the monotonic timestamp when their typing activity expires. */
    private val activeDeadlines = HashMap<String, Long>()

    val isEnabled: Boolean get() = enabled
    val isServiceConnected: Boolean get() = serviceConnected

    /** Turns hiding on or off (the user's setting). */
    fun setEnabled(enabled: Boolean, nowMs: Long): Decision {
        this.enabled = enabled
        return evaluate(nowMs)
    }

    /** [InputService] connected and can now control `SoftKeyboardController`. */
    fun onServiceConnected(nowMs: Long): Decision {
        serviceConnected = true
        return evaluate(nowMs)
    }

    /**
     * [InputService] unbound, interrupted, or destroyed. Clears transient
     * typing activity so a later reconnect (after Banking Pause or Assist on
     * demand turning off) never hides the keyboard on its own.
     */
    fun onServiceDisconnected(nowMs: Long): Decision {
        serviceConnected = false
        activeDeadlines.clear()
        return evaluate(nowMs)
    }

    /** Explicit PC typing session (`keyboard_on` / `keyboard_off` / Stop typing). */
    fun onKeyboardSession(pcId: String, active: Boolean, nowMs: Long): Decision {
        if (active) {
            activeDeadlines[pcId] = nowMs + idleTimeoutMs
        } else {
            activeDeadlines.remove(pcId)
        }
        return evaluate(nowMs)
    }

    /** Typing text or a text-editing key arrived from [pcId] for the phone's screen. */
    fun onTypingInput(pcId: String, nowMs: Long): Decision {
        activeDeadlines[pcId] = nowMs + idleTimeoutMs
        return evaluate(nowMs)
    }

    /**
     * A PC's session ended: screen mirroring stopped, pointer left the phone,
     * peer disconnected, or peer was unpaired.
     */
    fun onSessionEnded(pcId: String, nowMs: Long): Decision {
        activeDeadlines.remove(pcId)
        return evaluate(nowMs)
    }

    /** Everything stopped: core shutdown, app quit, Banking Pause, or screen off. */
    fun onReset(nowMs: Long): Decision {
        activeDeadlines.clear()
        return evaluate(nowMs)
    }

    /** The scheduled idle timer fired at [nowMs]. */
    fun onIdleTimeout(nowMs: Long): Decision = evaluate(nowMs)

    /** Evaluates the current desired state at [nowMs], pruning expired entries. */
    fun evaluate(nowMs: Long): Decision {
        val iter = activeDeadlines.entries.iterator()
        while (iter.hasNext()) {
            if (iter.next().value <= nowMs) iter.remove()
        }
        if (!enabled || !serviceConnected || activeDeadlines.isEmpty()) {
            return Decision(hidden = false, idleDelayMs = null)
        }
        val latestDeadline = activeDeadlines.values.maxOrNull() ?: return Decision(hidden = false, idleDelayMs = null)
        val delay = (latestDeadline - nowMs).coerceAtLeast(1L)
        return Decision(hidden = true, idleDelayMs = delay)
    }

    companion object {
        /** Restores the soft keyboard after 30 s with no PC typing activity. */
        const val DEFAULT_IDLE_TIMEOUT_MS = 30_000L

        /**
         * On, but for phones by vivo (iQOO too): while the keyboard is hidden there, only the first
         * letter from a PC reaches the text field and the rest wait until it's back (#1813). The
         * switch is still there for a phone that does it well.
         */
        fun onByDefault(brand: OemBrand = BackgroundAccess.detectOem()): Boolean = brand != OemBrand.VIVO

        /**
         * `mirror.input` key names that edit or navigate inside a text field,
         * as opposed to navigation/system keys (`back`, `home`, `recents`,
         * `notifications`, `lock`).
         */
        val TYPING_KEYS: Set<String> = setOf(
            "enter",
            "backspace",
            "delete",
            "left",
            "right",
            "up",
            "down",
            "tab",
            "copy",
            "cut",
            "select_all",
            "send",
        )

        /** Whether a `mirror.input` key name counts as active PC typing. */
        fun isTypingKey(key: String): Boolean = key in TYPING_KEYS
    }
}
