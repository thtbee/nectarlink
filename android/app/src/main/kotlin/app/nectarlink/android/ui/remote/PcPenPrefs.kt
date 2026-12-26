// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** What the stylus's side button does on the PC (**Settings › Control your PC › Stylus**). */
enum class StylusSideButton {
    /** The PC's own pen button: right click in most apps, Krita's palette. */
    Pen,

    /** Erases while held, for a pen with no eraser end. */
    Eraser,
}

/**
 * How hard the pen presses for the same line on the PC: the pressure is raised
 * to [exponent], so Soft reaches full pressure sooner and Firm later.
 */
enum class PressureFeel(val exponent: Float) {
    Soft(0.70f),
    Normal(1f),
    Firm(1.40f),
}

/** This phone's stylus settings, the same for every PC. */
data class StylusPrefs(
    /** Off: the stylus is a finger on the PC's screen, as before `mirror.pen`. */
    val useAsPen: Boolean = true,
    val sideButton: StylusSideButton = StylusSideButton.Pen,
    val pressureFeel: PressureFeel = PressureFeel.Normal,
)

/**
 * The stylus settings ([StylusPrefs]), whether this phone ever showed a stylus
 * (so Settings keeps the group for a Bluetooth pen that's off), and the
 * one-time hint, in `pc_viewer` beside the control mode ([PcControlModePrefs]).
 */
object PcPenPrefs {
    private const val PREFS = "pc_viewer"
    internal const val USE_AS_PEN = "stylus_use_as_pen"
    internal const val SIDE_BUTTON = "stylus_side_button"
    internal const val PRESSURE_FEEL = "stylus_pressure_feel"
    private const val SEEN = "stylus_seen"
    private const val HINT = "stylus_pen_hint_shown"

    internal const val BUTTON_PEN = "pen"
    internal const val BUTTON_ERASER = "eraser"
    internal const val FEEL_SOFT = "soft"
    internal const val FEEL_NORMAL = "normal"
    internal const val FEEL_FIRM = "firm"

    internal interface Store {
        fun getString(key: String): String?
        fun putString(key: String, value: String)
        fun getBoolean(key: String, default: Boolean): Boolean
        fun putBoolean(key: String, value: Boolean)
    }

    private class SharedStore(context: Context) : Store {
        private val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        override fun getString(key: String): String? = prefs.getString(key, null)
        override fun putString(key: String, value: String) = prefs.edit { putString(key, value) }
        override fun getBoolean(key: String, default: Boolean): Boolean = prefs.getBoolean(key, default)
        override fun putBoolean(key: String, value: Boolean) = prefs.edit { putBoolean(key, value) }
    }

    private fun store(context: Context): Store = SharedStore(context)

    @Volatile
    private var current: MutableStateFlow<StylusPrefs>? = null

    private fun flow(context: Context): MutableStateFlow<StylusPrefs> =
        current ?: synchronized(this) {
            current ?: MutableStateFlow(load(store(context))).also { current = it }
        }

    /** The stylus settings, updated as Settings changes them, so an open viewer follows. */
    fun prefs(context: Context): StateFlow<StylusPrefs> = flow(context).asStateFlow()

    /** Shows what's saved again: an import of another phone's settings wrote it. */
    fun reload(context: Context) {
        flow(context).value = load(store(context))
    }

    fun setUseAsPen(context: Context, on: Boolean) {
        store(context).putBoolean(USE_AS_PEN, on)
        flow(context).value = flow(context).value.copy(useAsPen = on)
    }

    fun setSideButton(context: Context, button: StylusSideButton) {
        store(context).putString(SIDE_BUTTON, encode(button))
        flow(context).value = flow(context).value.copy(sideButton = button)
    }

    fun setPressureFeel(context: Context, feel: PressureFeel) {
        store(context).putString(PRESSURE_FEEL, encode(feel))
        flow(context).value = flow(context).value.copy(pressureFeel = feel)
    }

    /** Whether a stylus was ever seen on this phone. */
    fun wasStylusSeen(context: Context): Boolean = store(context).getBoolean(SEEN, false)

    /** Notes that this phone has a stylus, so Settings keeps showing its group. */
    fun markStylusSeen(context: Context) {
        markStylusSeen(store(context))
    }

    /** True once, the first time the pen comes near a PC that takes it on this phone. */
    fun takePenHint(context: Context): Boolean = takePenHint(store(context))

    internal fun load(store: Store): StylusPrefs = StylusPrefs(
        useAsPen = store.getBoolean(USE_AS_PEN, true),
        sideButton = decodeButton(store.getString(SIDE_BUTTON)),
        pressureFeel = decodeFeel(store.getString(PRESSURE_FEEL)),
    )

    internal fun markStylusSeen(store: Store) {
        if (!store.getBoolean(SEEN, false)) store.putBoolean(SEEN, true)
    }

    internal fun takePenHint(store: Store): Boolean {
        if (store.getBoolean(HINT, false)) return false
        store.putBoolean(HINT, true)
        return true
    }

    internal fun encode(button: StylusSideButton): String = when (button) {
        StylusSideButton.Pen -> BUTTON_PEN
        StylusSideButton.Eraser -> BUTTON_ERASER
    }

    internal fun decodeButton(raw: String?): StylusSideButton = when (raw) {
        BUTTON_ERASER -> StylusSideButton.Eraser
        else -> StylusSideButton.Pen
    }

    internal fun encode(feel: PressureFeel): String = when (feel) {
        PressureFeel.Soft -> FEEL_SOFT
        PressureFeel.Normal -> FEEL_NORMAL
        PressureFeel.Firm -> FEEL_FIRM
    }

    internal fun decodeFeel(raw: String?): PressureFeel = when (raw) {
        FEEL_SOFT -> PressureFeel.Soft
        FEEL_FIRM -> PressureFeel.Firm
        else -> PressureFeel.Normal
    }
}
