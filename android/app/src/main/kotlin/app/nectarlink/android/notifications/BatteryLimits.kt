// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.content.Context
import androidx.compose.runtime.Immutable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The phone's own charging limits (#1219): a reminder to unplug at an upper
 * level, and to plug in at a lower one. Android lets no app stop charging
 * (that takes root or the maker's own tools), so these only remind. Off until
 * turned on in Settings › Battery and background, or in Desk clock's Customize:
 * many phones already stop at 80% themselves.
 */
@Immutable
data class BatteryLimits(
    val enabled: Boolean = false,
    val upperOn: Boolean = true,
    val upper: Int = 80,
    val lowerOn: Boolean = true,
    val lower: Int = 20,
    /** No sound overnight, or while Desk clock is dimmed for the night. */
    val silentAtNight: Boolean = true,
    /** Paired PCs alert at the same levels (the phone sends them). */
    val alertPc: Boolean = true,
) {
    /** The upper limit in force, or null when there's none. */
    val unplugAt: Int? get() = upper.takeIf { enabled && upperOn }

    /** The lower limit in force, or null when there's none. */
    val plugInAt: Int? get() = lower.takeIf { enabled && lowerOn }

    /** What paired PCs are told to alert at, or null to leave them to their own levels. */
    val unplugAtForPc: Int? get() = unplugAt?.takeIf { alertPc }
    val plugInAtForPc: Int? get() = plugInAt?.takeIf { alertPc }

    /**
     * Where the battery stands against the limits: at the upper one while on a
     * charger, at the lower one (or [CRITICAL_AT] and under) off it, or null.
     */
    fun reached(level: Int, powered: Boolean): Reached? {
        val up = unplugAt
        val low = plugInAt
        return when {
            up != null && powered && level >= up -> Reached.Unplug
            low != null && !powered && level <= low -> if (level <= CRITICAL_AT) Reached.Critical else Reached.PlugIn
            else -> null
        }
    }

    enum class Reached { Unplug, PlugIn, Critical }

    companion object {
        /** The upper limits on offer; 80 by default. */
        val UPPER_CHOICES = listOf(70, 75, 80, 85, 90, 95)

        /** The lower limits on offer; 20 by default. */
        val LOWER_CHOICES = listOf(10, 15, 20, 25, 30)

        /** At or under this, off a charger, a low battery is critical. */
        const val CRITICAL_AT = 10

        internal const val PREFS = "battery_limits"
        internal const val ENABLED = "enabled"
        internal const val UPPER_ON = "upper_on"
        internal const val UPPER = "upper"
        internal const val LOWER_ON = "lower_on"
        internal const val LOWER = "lower"
        internal const val SILENT_AT_NIGHT = "silent_at_night"
        internal const val ALERT_PC = "alert_pc"

        private val state = MutableStateFlow(BatteryLimits())

        @Volatile private var loaded = false

        /** The limits as set, kept up to date: Settings, Desk clock and the alerts all watch it. */
        fun flow(context: Context): StateFlow<BatteryLimits> {
            ensureLoaded(context)
            return state.asStateFlow()
        }

        fun current(context: Context): BatteryLimits = flow(context).value

        fun save(context: Context, limits: BatteryLimits) {
            ensureLoaded(context)
            val clean = limits.copy(
                upper = limits.upper.takeIf { it in UPPER_CHOICES } ?: BatteryLimits().upper,
                lower = limits.lower.takeIf { it in LOWER_CHOICES } ?: BatteryLimits().lower,
            )
            prefs(context).edit()
                .putBoolean(ENABLED, clean.enabled)
                .putBoolean(UPPER_ON, clean.upperOn)
                .putInt(UPPER, clean.upper)
                .putBoolean(LOWER_ON, clean.lowerOn)
                .putInt(LOWER, clean.lower)
                .putBoolean(SILENT_AT_NIGHT, clean.silentAtNight)
                .putBoolean(ALERT_PC, clean.alertPc)
                .apply()
            state.value = clean
        }

        private fun ensureLoaded(context: Context) {
            if (loaded) return
            synchronized(this) {
                if (loaded) return
                state.value = read(context)
                loaded = true
            }
        }

        /** Shows what's saved again: an import of another phone's settings wrote it. */
        fun reload(context: Context) = synchronized(this) {
            state.value = read(context)
            loaded = true
        }

        private fun read(context: Context): BatteryLimits {
            val p = prefs(context)
            val d = BatteryLimits()
            return BatteryLimits(
                enabled = p.getBoolean(ENABLED, d.enabled),
                upperOn = p.getBoolean(UPPER_ON, d.upperOn),
                upper = p.getInt(UPPER, d.upper).takeIf { it in UPPER_CHOICES } ?: d.upper,
                lowerOn = p.getBoolean(LOWER_ON, d.lowerOn),
                lower = p.getInt(LOWER, d.lower).takeIf { it in LOWER_CHOICES } ?: d.lower,
                silentAtNight = p.getBoolean(SILENT_AT_NIGHT, d.silentAtNight),
                alertPc = p.getBoolean(ALERT_PC, d.alertPc),
            )
        }

        private fun prefs(context: Context) =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    }
}
