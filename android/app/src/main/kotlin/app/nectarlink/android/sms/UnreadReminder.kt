// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.sms

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Telephony
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.core.SmsThread

/**
 * A notification for a conversation a PC marked unread. The phone's messaging app keeps its own
 * unread state and doesn't follow a change made in the phone's messages (AOSP Messaging reads a
 * message's state only as it arrives), so this is what the phone shows for it. Tapping it opens
 * the conversation in the messaging app.
 */
internal object UnreadReminder {
    private const val CHANNEL = "unread_from_pc"
    private const val TAG = "unread-from-pc"

    /** Shows [thread] as unread. False when notifications aren't allowed. */
    fun show(context: Context, thread: SmsThread): Boolean {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        val id = thread.id.toIntOrNull() ?: return false
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.unread_from_pc_channel), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val who = thread.names.filter { it.isNotBlank() }.ifEmpty { thread.addresses }.joinToString(", ")
        val open = PendingIntent.getActivity(
            context,
            id,
            conversationIntent(context, thread.addresses.firstOrNull()),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(who)
            .setContentText(thread.snippet.ifBlank { context.getString(R.string.unread_from_pc_text) })
            .setSubText(context.getString(R.string.unread_from_pc_text))
            .setContentIntent(open)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setWhen(thread.date)
            .build()
        return runCatching { NotificationManagerCompat.from(context).notify(TAG, id, notification) }.isSuccess
    }

    /** Takes the notification of [thread] away (it was read). */
    fun clear(context: Context, thread: String) {
        val id = thread.toIntOrNull() ?: return
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, id) }
    }

    /** The messaging app's conversation with a number (its compose screen opens on it). */
    private fun conversationIntent(context: Context, address: String?): Intent =
        Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:" + Uri.encode(address.orEmpty()))).apply {
            Telephony.Sms.getDefaultSmsPackage(context)?.let { setPackage(it) }
        }
}
