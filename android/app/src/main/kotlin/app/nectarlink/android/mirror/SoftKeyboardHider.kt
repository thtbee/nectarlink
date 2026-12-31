// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Hides the phone's on-screen keyboard through [InputService]'s
 * `SoftKeyboardController` while a PC is typing on the phone (#921) or has its
 * mouse over on it (#1796), and restores `SHOW_MODE_AUTO` as soon as typing
 * ends, the mirror closes, the mouse leaves, the session drops, the idle
 * timeout elapses, or Assist stops.
 *
 * Respects Assist on demand: never enables [InputService] itself, and only
 * hides the keyboard while the accessibility service is connected.
 */
object SoftKeyboardHider {
    internal const val PREFS = "soft_keyboard_hider"
    internal const val ENABLED = "enabled"

    private val lock = Any()
    private val main = Handler(Looper.getMainLooper())
    private val state = SoftKeyboardState()

    private val _enabled = MutableStateFlow(true)
    /** Whether hiding the on-screen keyboard while typing from a PC is enabled ([SoftKeyboardState.onByDefault]). */
    val enabled: StateFlow<Boolean> = _enabled.asStateFlow()

    private val syncOnMain = Runnable { applyCurrentOnMain() }
    private val idleTimeout = Runnable {
        synchronized(lock) { state.onIdleTimeout(now()) }
        applyCurrentOnMain()
    }

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun now(): Long = SystemClock.elapsedRealtime()

    /** Reads the saved preference at process start. */
    fun init(context: Context) {
        val saved = isEnabled(context)
        _enabled.value = saved
        synchronized(lock) { state.setEnabled(saved, now()) }
        scheduleSync()
    }

    fun isEnabled(context: Context): Boolean = prefs(context).getBoolean(ENABLED, SoftKeyboardState.onByDefault())

    /** The user's switch in Settings › Screen and control. */
    fun setEnabled(context: Context, on: Boolean) {
        prefs(context).edit { putBoolean(ENABLED, on) }
        _enabled.value = on
        synchronized(lock) { state.setEnabled(on, now()) }
        scheduleSync()
    }

    /** Called when [InputService] connects. */
    fun onServiceConnected() {
        synchronized(lock) { state.onServiceConnected(now()) }
        scheduleSync()
    }

    /** Called when [InputService] unbinds or is destroyed. */
    fun onServiceDisconnected() {
        synchronized(lock) { state.onServiceDisconnected(now()) }
        scheduleSync()
    }

    /** Explicit PC keyboard session started or stopped (`keyboard_on` / `keyboard_off` / Stop typing). */
    fun onKeyboardSession(pcId: String, active: Boolean) {
        synchronized(lock) { state.onKeyboardSession(pcId, active, now()) }
        scheduleSync()
    }

    /** Typing text or a text-editing key arrived from [pcId] for the phone's screen. */
    fun onTypingInput(pcId: String) {
        synchronized(lock) { state.onTypingInput(pcId, now()) }
        scheduleSync()
    }

    /** The mouse of [pcId] came over onto the phone's screen (Beside this PC). */
    fun onPointerEntered(pcId: String) {
        synchronized(lock) { state.onPointerEntered(pcId, now()) }
        scheduleSync()
    }

    /** The mouse of [pcId] moved or clicked here; [arrived]: the phone still has a pointer for it. */
    fun onPointerMoved(pcId: String, arrived: Boolean) {
        val changed = synchronized(lock) { state.onPointerMoved(pcId, arrived, now()) }
        if (changed) scheduleSync()
    }

    /** A PC's mirror session closed: its typing is over, but its mouse may still be here. */
    fun onMirrorEnded(pcId: String) = onKeyboardSession(pcId, false)

    /** A PC's pointer left the phone, or the PC disconnected or was removed. */
    fun onSessionEnded(pcId: String) {
        synchronized(lock) { state.onSessionEnded(pcId, now()) }
        scheduleSync()
    }

    /** Core stopped, app quit, Banking Pause triggered, Assist turned off, or screen went off. */
    fun onReset() {
        synchronized(lock) { state.onReset(now()) }
        scheduleSync()
    }

    private fun scheduleSync() {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            main.removeCallbacks(syncOnMain)
            applyCurrentOnMain()
        } else {
            main.removeCallbacks(syncOnMain)
            main.post(syncOnMain)
        }
    }

    private fun applyCurrentOnMain() {
        val decision = synchronized(lock) { state.evaluate(now()) }
        main.removeCallbacks(idleTimeout)
        decision.idleDelayMs?.let { main.postDelayed(idleTimeout, it) }
        InputService.setSoftKeyboardHidden(decision.hidden)
    }
}
