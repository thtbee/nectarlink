// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.OemBrand

/**
 * Decides when [InputService] should hide the phone's on-screen keyboard
 * while a PC is typing into it (#921) or has its mouse over on it (Beside
 * this PC, #1796). Kept apart from Android so every transition can be tested
 * directly.
 *
 * The keyboard stays hidden only while:
 * 1. The user's setting is on (default);
 * 2. [InputService] is connected; and
 * 3. At least one PC has an active typing session or sent typing input
 *    within [idleTimeoutMs], or has its mouse here and used it within
 *    [pointerIdleMs].
 *
 * The mouse hides it before the first click: a click into a text field would
 * show it for a moment and shift the page. Taps in a mirror window don't, since
 * people click the phone's own keyboard there.
 *
 * As soon as any of those stops holding (typing ends, mirror closes,
 * pointer leaves, peer disconnects, idle timeout elapses, the setting is
 * turned off, or the service disconnects), [Decision.hidden] returns to
 * `false` so the keyboard is never left hidden.
 */
internal class SoftKeyboardState(
    private val idleTimeoutMs: Long = DEFAULT_IDLE_TIMEOUT_MS,
    private val pointerIdleMs: Long = POINTER_IDLE_MS,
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

    /** PCs whose mouse came over and hasn't left. Being here hides nothing by itself: [pointerDeadlines] does. */
    private val pointerPcs = HashSet<String>()

    /** PCs of [pointerPcs] mapped to when their mouse counts as forgotten here. */
    private val pointerDeadlines = HashMap<String, Long>()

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
     * demand turning off) never hides the keyboard on its own. A mouse still
     * here hides it again once it moves.
     */
    fun onServiceDisconnected(nowMs: Long): Decision {
        serviceConnected = false
        activeDeadlines.clear()
        pointerDeadlines.clear()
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
        if (pcId in pointerPcs) pointerDeadlines[pcId] = nowMs + pointerIdleMs
        return evaluate(nowMs)
    }

    /** The mouse of [pcId] came over onto the phone. */
    fun onPointerEntered(pcId: String, nowMs: Long): Decision {
        pointerPcs.add(pcId)
        pointerDeadlines[pcId] = nowMs + pointerIdleMs
        return evaluate(nowMs)
    }

    /**
     * The mouse of [pcId] moved, clicked or scrolled here; [arrived] is false
     * when the phone has no pointer for it any more (Elevated stopped).
     * Returns whether what's hidden may have changed: moves come by the
     * hundred each second, and most only push the deadline out.
     */
    fun onPointerMoved(pcId: String, arrived: Boolean, nowMs: Long): Boolean {
        if (pcId !in pointerPcs) return false
        if (!arrived) return pointerDeadlines.remove(pcId) != null
        return pointerDeadlines.put(pcId, nowMs + pointerIdleMs) == null
    }

    /** A PC is done with the phone: its pointer left, it disconnected, or it was unpaired. */
    fun onSessionEnded(pcId: String, nowMs: Long): Decision {
        activeDeadlines.remove(pcId)
        pointerPcs.remove(pcId)
        pointerDeadlines.remove(pcId)
        return evaluate(nowMs)
    }

    /**
     * Everything stopped: core shutdown, app quit, Banking Pause, or screen
     * off. A mouse still here afterwards (the screen came back on) hides the
     * keyboard again once it moves.
     */
    fun onReset(nowMs: Long): Decision {
        activeDeadlines.clear()
        pointerDeadlines.clear()
        return evaluate(nowMs)
    }

    /** The scheduled idle timer fired at [nowMs]. */
    fun onIdleTimeout(nowMs: Long): Decision = evaluate(nowMs)

    /** Evaluates the current desired state at [nowMs], pruning expired entries. */
    fun evaluate(nowMs: Long): Decision {
        activeDeadlines.values.removeAll { it <= nowMs }
        pointerDeadlines.values.removeAll { it <= nowMs }
        val latestDeadline = (activeDeadlines.values + pointerDeadlines.values).maxOrNull()
        if (!enabled || !serviceConnected || latestDeadline == null) {
            return Decision(hidden = false, idleDelayMs = null)
        }
        val delay = (latestDeadline - nowMs).coerceAtLeast(1L)
        return Decision(hidden = true, idleDelayMs = delay)
    }

    companion object {
        /** Restores the soft keyboard after 30 s with no PC typing activity. */
        const val DEFAULT_IDLE_TIMEOUT_MS = 30_000L

        /**
         * Restores it after 2 min with the PC's mouse here but untouched, for
         * someone who picks the phone up meanwhile. Longer than for typing:
         * reading a page mustn't bring it up over a focused text field.
         */
        const val POINTER_IDLE_MS = 120_000L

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
