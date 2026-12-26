// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.core.Battery
import java.util.Calendar
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * The phone's own charging limit alerts (#1219), from [BatteryLimits]: "Unplug
 * your phone" once it reaches the upper limit on a charger, "Plug in your
 * phone" once it gets down to the lower one off it. Once each until the
 * battery moves on, so a phone holding at its limit isn't told every minute.
 * While Desk clock is open it shows the alert itself, so nothing is posted.
 * Its own notification channel, so it can be turned off in Android's settings.
 */
object PhoneBatteryAlerts {
    private const val CHANNEL = "phone_battery_limits"
    private const val TAG = "phone_battery_limits"
    private const val ID_UPPER = 1
    private const val ID_LOWER = 2

    /** How far under the upper limit it has to drop, still plugged in, before reaching it again is news. */
    internal const val UPPER_DROP = 5

    /** How far over the lower limit it has to charge before getting down to it again is news. */
    internal const val LOWER_RECOVERY = 10

    /** Snooze 15 min: one more reminder then, if it's still on the charger at its limit. */
    internal const val SNOOZE_MS = 15 * 60_000L

    /** Quiet hours for "Silent at night": from 22:00 to 07:00. */
    internal const val NIGHT_FROM_HOUR = 22
    internal const val NIGHT_TO_HOUR = 7

    const val ACTION_SNOOZE = "app.nectarlink.android.action.BATTERY_LIMIT_SNOOZE"
    const val ACTION_DISMISS = "app.nectarlink.android.action.BATTERY_LIMIT_DISMISS"

    /** What the phone has been told already. */
    internal class Watch {
        var toldUpper = false
        var toldLower = false

        /** The first report only sets the scene: on a charger past the limit already isn't news. */
        var seen = false

        /** When a snoozed upper alert reminds again ([SystemClock.elapsedRealtime]), or null. */
        var remindAt: Long? = null

        fun reminderDue(now: Long): Boolean = remindAt?.let { now >= it } == true

        /** The limits what was told was about: a new limit starts afresh. */
        var unplugAt: Int? = null
        var plugInAt: Int? = null
    }

    /** A new alert to post, at [level] percent. */
    internal sealed interface Alert {
        val level: Int

        data class Unplug(override val level: Int) : Alert

        data class PlugIn(override val level: Int) : Alert
    }

    /** What to do with a report: post [alert] (if any), take either notification away. */
    internal data class Decision(
        val alert: Alert? = null,
        val clearUpper: Boolean = false,
        val clearLower: Boolean = false,
    )

    /**
     * The rule, kept apart for tests:
     * - The upper alert comes once when a phone on a charger gets to [unplugAt], or is
     *   plugged in when it's there already, but not on the very first report (a phone
     *   that was charging past its limit before NectarLink started isn't news). It
     *   clears when unplugged, or after dropping [UPPER_DROP] under the limit on the
     *   charger. A snoozed one reminds once at [Watch.remindAt] if it's still there.
     * - The lower alert comes once when a phone off the charger gets down to [plugInAt],
     *   even on the first report, and clears when plugged in or after charging
     *   [LOWER_RECOVERY] past it.
     * A null limit is off, and a changed one starts afresh: what was said is taken away.
     */
    internal fun decide(
        level: Int,
        powered: Boolean,
        unplugAt: Int?,
        plugInAt: Int?,
        now: Long,
        watch: Watch,
    ): Decision {
        var clearUpper = false
        var clearLower = false
        if (unplugAt == null || unplugAt != watch.unplugAt || !powered || level <= unplugAt - UPPER_DROP) {
            if (watch.toldUpper) clearUpper = true
            watch.toldUpper = false
            watch.remindAt = null
        }
        if (plugInAt == null || plugInAt != watch.plugInAt || powered || level >= plugInAt + LOWER_RECOVERY) {
            if (watch.toldLower) clearLower = true
            watch.toldLower = false
        }
        watch.unplugAt = unplugAt
        watch.plugInAt = plugInAt
        val first = !watch.seen
        watch.seen = true
        val atUpper = unplugAt != null && powered && level >= unplugAt
        val atLower = plugInAt != null && !powered && level <= plugInAt
        val alert = when {
            atUpper && !watch.toldUpper -> {
                watch.toldUpper = true
                if (first) null else Alert.Unplug(level)
            }
            atUpper && watch.reminderDue(now) -> {
                watch.remindAt = null
                Alert.Unplug(level)
            }
            atLower && !watch.toldLower -> {
                watch.toldLower = true
                Alert.PlugIn(level)
            }
            else -> null
        }
        return Decision(alert, clearUpper, clearLower)
    }

    /** Snooze the upper alert: one reminder in [SNOOZE_MS], if it's still told then. */
    internal fun snooze(now: Long, watch: Watch) {
        if (watch.toldUpper) watch.remindAt = now + SNOOZE_MS
    }

    /** Whether [hour] (0 to 23) is in the quiet hours. */
    internal fun isNightHour(hour: Int): Boolean = hour >= NIGHT_FROM_HOUR || hour < NIGHT_TO_HOUR

    private val watch = Watch()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var reminder: Job? = null

    @Volatile private var lastLevel: Int? = null
    @Volatile private var lastPowered = false

    /** Desk clock is open: it shows the alert itself. */
    @Volatile var deskShowing = false

    /** Desk clock is dimmed for the night: "Silent at night" keeps alerts quiet. */
    @Volatile var deskNight = false

    /** The phone's battery changed. */
    fun onBattery(context: Context, battery: Battery) {
        lastLevel = battery.level.toInt()
        lastPowered = battery.charging || battery.plugged != null
        check(context)
    }

    /** An unchanged battery broadcast can be the first one after a long sleep. */
    fun checkReminder(context: Context) {
        if (synchronized(watch) { watch.reminderDue(SystemClock.elapsedRealtime()) }) check(context)
    }

    /** The limits changed: what's posted may no longer hold, or something new may. */
    fun onLimits(context: Context) = check(context)

    private fun check(context: Context) {
        val level = lastLevel ?: return
        val limits = BatteryLimits.current(context)
        val decision = synchronized(watch) {
            decide(level, lastPowered, limits.unplugAt, limits.plugInAt, SystemClock.elapsedRealtime(), watch)
        }
        val manager = NotificationManagerCompat.from(context)
        if (decision.clearUpper) runCatching { manager.cancel(TAG, ID_UPPER) }
        if (decision.clearLower) runCatching { manager.cancel(TAG, ID_LOWER) }
        if (decision.clearUpper) synchronized(this) { reminder?.cancel() }
        decision.alert?.let { if (!deskShowing) post(context, it, limits) }
    }

    /** Snooze 15 min from the notification: it goes, and comes back once if still at the limit. */
    fun snooze(context: Context) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, ID_UPPER) }
        synchronized(watch) { snooze(SystemClock.elapsedRealtime(), watch) }
        val app = context.applicationContext
        synchronized(this) {
            reminder?.cancel()
            reminder = scope.launch {
                delay(SNOOZE_MS)
                check(app)
            }
        }
    }

    fun dismiss(context: Context, upper: Boolean) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, if (upper) ID_UPPER else ID_LOWER) }
    }

    private fun post(context: Context, alert: Alert, limits: BatteryLimits) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                context.getString(R.string.channel_battery_limits),
                NotificationManager.IMPORTANCE_DEFAULT,
            ),
        )
        val upper = alert is Alert.Unplug
        val id = if (upper) ID_UPPER else ID_LOWER
        val open = PendingIntent.getActivity(
            context,
            TAG.hashCode() + id,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val quiet = limits.silentAtNight &&
            (deskNight || isNightHour(Calendar.getInstance().get(Calendar.HOUR_OF_DAY)))
        val builder = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(
                context.getString(if (upper) R.string.battery_limit_unplug_title else R.string.battery_limit_plug_in_title),
            )
            .setContentText(
                context.getString(
                    if (upper) R.string.battery_limit_unplug_text else R.string.battery_limit_plug_in_text,
                    alert.level,
                ),
            )
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setContentIntent(open)
            .setAutoCancel(true)
            .setSilent(quiet)
        if (upper) {
            builder.addAction(0, context.getString(R.string.battery_limit_snooze), action(context, ACTION_SNOOZE, id))
        }
        builder.addAction(0, context.getString(R.string.action_dismiss), action(context, ACTION_DISMISS, id))
        runCatching { NotificationManagerCompat.from(context).notify(TAG, id, builder.build()) }
    }

    private fun action(context: Context, action: String, id: Int): PendingIntent = PendingIntent.getBroadcast(
        context,
        action.hashCode() + id,
        Intent(context, ActionReceiver::class.java).setAction(action).putExtra(ActionReceiver.EXTRA_UPPER, id == ID_UPPER),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    /** The notification's Snooze 15 min and Dismiss. */
    class ActionReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                ACTION_SNOOZE -> snooze(context)
                ACTION_DISMISS -> dismiss(context, intent.getBooleanExtra(EXTRA_UPPER, true))
            }
        }

        companion object {
            const val EXTRA_UPPER = "upper"
        }
    }
}
