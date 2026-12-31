// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.tasks.TaskReminderRules.Trigger
import java.time.ZoneId

/**
 * Reminders of the Desk clock's tasks (#1470) with Android: one alarm for whatever comes
 * next ([TaskReminderRules.next]), set again after each change, a restart, an update and a
 * change of the clock or time zone.
 *
 * To the minute needs Android's "Alarms & reminders" permission. Without it (and in the
 * Play build, which never asks for it: Play reviews apps that do), two alarms stand in: an
 * inexact one, which Android may hold back up to an hour while the phone sleeps, and an
 * exact one that needs no permission but only lives as long as the app runs.
 */
internal object TaskReminders {
    private const val TAG = "desk_task_reminder"

    /** The exact stand-in that's set, to take it away again. */
    private var whileRunning: AlarmManager.OnAlarmListener? = null

    /** Shows the reminders that have come, and sets the alarm for the next one. */
    fun check(context: Context, trigger: Trigger) {
        val app = context.applicationContext
        val store = DeskTaskStore.get(app)
        val round = store.remind(trigger)
        schedule(app) { store.tasks.value }
        for (task in round.quiet) TaskReminderNotifications.quiet(app, task)
        for (come in round.come) TaskReminderNotifications.show(app, come.task, come.late)
    }

    /** The list changed: a reminder that was answered goes, and the alarm follows the new times. */
    fun onChange(context: Context, before: List<DeskTask>, after: List<DeskTask>) {
        val alerting = after.filter { it.alerting }.mapTo(HashSet()) { it.id }
        before.filter { it.alerting && it.id !in alerting }.forEach { TaskReminderNotifications.cancel(context, it.id) }
        val zone = ZoneId.systemDefault()
        if (TaskReminderRules.next(before, zone) != TaskReminderRules.next(after, zone)) schedule(context) { after }
    }

    /** Whether reminders come to the minute, whatever the phone is doing. */
    fun exact(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
            context.getSystemService(AlarmManager::class.java)?.canScheduleExactAlarms() == true

    /** Android's page to allow exact alarms, or null where there's nothing to allow. */
    fun exactSettings(context: Context): Intent? =
        if (BuildConfig.PLAY || Build.VERSION.SDK_INT < Build.VERSION_CODES.S || exact(context)) {
            null
        } else {
            Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.fromParts("package", context.packageName, null))
        }

    // [newest] is read in here, once it's this one's turn: the alarm set last is for the newest list.
    // Not needed for either stand-in alarm; the exact one is only set once Android says it may be.
    @SuppressLint("MissingPermission", "ScheduleExactAlarm")
    @Synchronized
    private fun schedule(context: Context, newest: () -> List<DeskTask>) {
        val alarms = context.getSystemService(AlarmManager::class.java) ?: return
        val due = TaskReminderReceiver.due(context)
        whileRunning?.let(alarms::cancel)
        whileRunning = null
        val at = TaskReminderRules.next(newest(), ZoneId.systemDefault())
        if (at == null) {
            alarms.cancel(due)
            return
        }
        val exact = exact(context) &&
            runCatching { alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, due) }.isSuccess
        if (exact) return
        runCatching { alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, due) }
        val listener = AlarmManager.OnAlarmListener {
            check(context, Trigger.Alarm)
            DeskTaskStore.get(context).flush()
        }
        whileRunning = listener
        runCatching { alarms.setExact(AlarmManager.RTC_WAKEUP, at, TAG, listener, Handler(Looper.getMainLooper())) }
    }
}
