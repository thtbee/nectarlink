// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.RingtoneManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.tasks.TaskReminderRules.epoch
import app.nectarlink.android.ui.desk.TaskReminderActivity
import java.time.LocalDateTime
import java.time.ZoneId

/**
 * A reminder's notification (#1470). A plain one makes one short sound and vibrates; a task
 * that rings plays the phone's alarm sound over and over until it's answered. Android plays
 * both, so the volume, Do Not Disturb and the user's choices for each channel hold: ringing
 * counts as an alarm, which Do Not Disturb lets through when it lets alarms through.
 *
 * On the lock screen the task itself follows Android's setting for sensitive notifications.
 * NectarLink's own notifications never go to a PC.
 */
internal object TaskReminderNotifications {
    private const val CHANNEL = "desk_task_reminders"
    private const val CHANNEL_RING = "desk_task_ringing"
    private const val TAG = "desk_task:"
    private const val ID = 1

    fun show(context: Context, task: DeskTask, late: Boolean) = post(context, task, late, silent = false)

    /** It rang long enough: the reminder stays, without a sound. */
    fun quiet(context: Context, task: DeskTask) {
        // Away first: an update alone can leave the sound going.
        cancel(context, task.id)
        post(context, task, late = false, silent = true)
    }

    fun cancel(context: Context, id: String) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG + id, ID) }
    }

    private fun post(context: Context, task: DeskTask, late: Boolean, silent: Boolean) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        createChannels(context)
        val rings = task.ringingSince != null && !silent
        val notification = build(context, task, rings, late, silent)
        runCatching { NotificationManagerCompat.from(context).notify(TAG + task.id, ID, notification) }
    }

    internal fun build(context: Context, task: DeskTask, rings: Boolean, late: Boolean, silent: Boolean): Notification {
        val time = task.due?.let {
            TaskTimes.text(context, context.resources.configuration.locales[0], it, LocalDateTime.now())
        }.orEmpty()
        val text = context.getString(if (late) R.string.desk_task_was_due else R.string.desk_task_due, time)
        val open = PendingIntent.getActivity(
            context,
            0,
            TaskReminderActivity.intent(context, task.id),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = TaskReminderReceiver.button(context, TaskReminderReceiver.ACTION_STOP, task.id)
        val channel = if (rings) CHANNEL_RING else CHANNEL
        val hidden = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.desk_task_reminder))
            .setContentText(text)
            .build()
        val builder = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(task.text)
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text).setBigContentTitle(task.text))
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(hidden)
            .setCategory(if (rings) NotificationCompat.CATEGORY_ALARM else NotificationCompat.CATEGORY_REMINDER)
            .setPriority(if (rings) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_DEFAULT)
            .setContentIntent(open)
            .setDeleteIntent(stop)
            .setOngoing(rings)
            .setSilent(silent)
            // Apart from the other reminders: Android 16 groups them by itself otherwise, and
            // then mutes one that comes while another still shows.
            .setGroup(TAG + task.id)
        task.due?.let { builder.setWhen(it.epoch(ZoneId.systemDefault())).setShowWhen(true) }
        if (rings) {
            // Play keeps full-screen notifications to calling and alarm apps: there it rings
            // with a heads-up notification.
            if (!BuildConfig.PLAY) builder.setFullScreenIntent(open, true)
            builder.addAction(0, context.getString(R.string.action_stop), stop)
        }
        builder.addAction(
            0,
            context.getString(R.string.desk_task_snooze),
            TaskReminderReceiver.button(context, TaskReminderReceiver.ACTION_SNOOZE, task.id),
        )
        builder.addAction(
            0,
            context.getString(R.string.action_done),
            TaskReminderReceiver.button(context, TaskReminderReceiver.ACTION_DONE, task.id),
        )
        return builder.build().apply {
            // The sound repeats until the notification goes.
            if (rings) flags = flags or Notification.FLAG_INSISTENT
        }
    }

    private fun createChannels(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_desk_tasks), NotificationManager.IMPORTANCE_DEFAULT)
                .apply { enableVibration(true) },
        )
        val sound = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL_RING, context.getString(R.string.channel_desk_tasks_ringing), NotificationManager.IMPORTANCE_HIGH)
                .apply {
                    setSound(
                        sound,
                        AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_ALARM)
                            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                            .build(),
                    )
                    enableVibration(true)
                    vibrationPattern = longArrayOf(0, 600, 400, 600, 400)
                },
        )
    }
}
