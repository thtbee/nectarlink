// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import app.nectarlink.android.tasks.TaskReminderRules.Trigger

/**
 * The alarm of the Desk clock's reminders (#1470), the buttons on their notifications, and
 * what moves an alarm or takes it away: a restart, an update, the clock, the time zone and
 * Android's permission for exact alarms.
 */
class TaskReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val store = DeskTaskStore.get(context)
        val id = intent.data?.schemeSpecificPart
        when (intent.action) {
            ACTION_DUE -> TaskReminders.check(context, Trigger.Alarm)
            ACTION_DONE -> id?.let(store::finish)
            ACTION_SNOOZE -> id?.let(store::snooze)
            ACTION_STOP -> id?.let(store::answer)
            Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED -> TaskReminders.check(context, Trigger.Restart)
            Intent.ACTION_TIME_CHANGED,
            Intent.ACTION_TIMEZONE_CHANGED,
            AlarmManager.ACTION_SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED,
            -> TaskReminders.check(context, Trigger.Check)
            else -> return
        }
        store.flush()
    }

    companion object {
        const val ACTION_DUE = "app.nectarlink.android.action.DESK_TASK_DUE"
        const val ACTION_DONE = "app.nectarlink.android.action.DESK_TASK_DONE"
        const val ACTION_SNOOZE = "app.nectarlink.android.action.DESK_TASK_SNOOZE"
        const val ACTION_STOP = "app.nectarlink.android.action.DESK_TASK_STOP"

        /** The task an intent is about: its random ID, never what it says. */
        fun data(id: String): Uri = Uri.fromParts("desk-task", id, null)

        fun due(context: Context): PendingIntent = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, TaskReminderReceiver::class.java).setAction(ACTION_DUE),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        fun button(context: Context, action: String, id: String): PendingIntent = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, TaskReminderReceiver::class.java).setAction(action).setData(data(id)),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }
}
