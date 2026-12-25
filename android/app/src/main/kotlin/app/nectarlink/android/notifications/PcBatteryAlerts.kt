// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import app.nectarlink.android.R
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.core.Battery
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.ConcurrentHashMap

/**
 * Battery alerts on Android for paired PCs, phones and tablets (#1098): low
 * battery while unplugged, and fully charged while plugged in. Once each until
 * the battery moves on. Settings › Battery and background › Other devices'
 * battery alerts turns them off (#1693), as their notification channel does in
 * Android's settings, where some phones hide the channels.
 */
object PcBatteryAlerts {
    internal const val CHANNEL = "pc_battery"
    private const val TAG = "pc_battery"
    internal const val PREFS = "device_battery_alerts"
    internal const val ON = "on"

    private val on = MutableStateFlow(true)
    private var loaded = false

    /** Held while one is shown and while the switch turns, so none shows after it's off. */
    private val showing = Any()

    /** Whether the alerts show at all; on unless turned off. */
    fun enabled(context: Context): StateFlow<Boolean> {
        synchronized(showing) {
            if (!loaded) on.value = prefs(context).getBoolean(ON, true)
            loaded = true
        }
        return on.asStateFlow()
    }

    /**
     * Turns the alerts on or off. Off takes away the ones showing. What each device's battery
     * did is still followed ([decide]), so turned on again they don't tell what is old by then.
     */
    fun setEnabled(context: Context, enabled: Boolean) = synchronized(showing) {
        loaded = true
        prefs(context).edit { putBoolean(ON, enabled) }
        on.value = enabled
        if (!enabled) {
            runCatching {
                val manager = context.getSystemService(NotificationManager::class.java)
                // Also those of devices this process hasn't heard from yet.
                for (shown in manager.activeNotifications) if (shown.tag == TAG) manager.cancel(TAG, shown.id)
            }
        }
    }

    /** Whether Android shows them: NectarLink may post notifications, and their channel isn't turned off. */
    fun allowedByAndroid(context: Context): Boolean = NotificationManagerCompat.from(context).run {
        areNotificationsEnabled() && getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE
    }

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** At or below this, unplugged, a paired device's battery is low (the PC's own default). */
    internal const val LOW_AT = 15

    /** At or above this, plugged in, a paired device's battery is full. */
    internal const val FULL_AT = 100

    /** How far above [LOW_AT] it has to charge before a new low is news. */
    internal const val RECOVERY = 10

    /**
     * How far below [FULL_AT] it has to fall, still plugged in, before a new full
     * is news: trickle charging and laptops holding their charge drift 100, 99,
     * 100 for hours.
     */
    internal const val FULL_DROP = 5

    /** Per-device alert state, kept until the device recovers or unpairs. */
    internal data class Watch(
        var toldLow: Boolean = false,
        var toldFull: Boolean = false,
        var seen: Boolean = false,
    )

    private val watches = ConcurrentHashMap<String, Watch>()

    /** What to do with a battery report. */
    internal enum class Action { AlertLow, AlertFull, Clear, Nothing }

    /**
     * The rule, kept apart for tests:
     * - Low and unplugged alerts once (even right after connecting) until
     *   plugged in or charged past [LOW_AT] + [RECOVERY].
     * - Full while charging alerts once after connecting (an already-full
     *   device on first report isn't news) until unplugged or down [FULL_DROP]
     *   from [FULL_AT].
     */
    internal fun decide(level: Int, powered: Boolean, watch: Watch): Action {
        val low = !powered && level <= LOW_AT
        val full = powered && level >= FULL_AT
        var cleared = false
        if (powered || level >= LOW_AT + RECOVERY) {
            if (watch.toldLow) {
                watch.toldLow = false
                cleared = true
            }
        }
        if (!powered || level <= FULL_AT - FULL_DROP) {
            if (watch.toldFull) {
                watch.toldFull = false
                cleared = true
            }
        }
        val first = !watch.seen
        watch.seen = true
        return when {
            low && !watch.toldLow -> {
                watch.toldLow = true
                Action.AlertLow
            }
            full && !watch.toldFull -> {
                watch.toldFull = true
                if (!first) Action.AlertFull else Action.Nothing
            }
            cleared -> Action.Clear
            else -> Action.Nothing
        }
    }

    /** Any paired device [id] named [name] reported [battery]. */
    fun onBattery(context: Context, id: String, name: String, battery: Battery) {
        val powered = battery.charging || battery.plugged != null
        val watch = watches.computeIfAbsent(id) { Watch() }
        val action = synchronized(watch) { decide(battery.level.toInt(), powered, watch) }
        when (action) {
            Action.AlertLow -> show(
                context,
                id,
                context.getString(R.string.pc_battery_low_title, name),
                context.getString(R.string.pc_battery_low_text, battery.level.toInt()),
            )
            Action.AlertFull -> show(
                context,
                id,
                context.getString(R.string.device_battery_full_title, name),
                context.getString(R.string.device_battery_full_text),
            )
            Action.Clear -> runCatching { NotificationManagerCompat.from(context).cancel(TAG, id.hashCode()) }
            Action.Nothing -> Unit
        }
    }

    /** The device was unpaired: forget it, and take its warning away. */
    fun forget(context: Context, id: String) {
        watches.remove(id)
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, id.hashCode()) }
    }

    private fun show(context: Context, id: String, title: String, text: String): Unit = synchronized(showing) {
        if (!enabled(context).value) return
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_pc_battery), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val open = PendingIntent.getActivity(
            context,
            id.hashCode(),
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(text)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, id.hashCode(), notification) }
    }
}
