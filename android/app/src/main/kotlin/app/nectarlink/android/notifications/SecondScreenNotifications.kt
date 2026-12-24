// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.notifications

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import app.nectarlink.android.R
import app.nectarlink.android.ui.MainActivity

object SecondScreenNotifications {
    private const val CHANNEL_ID = "second_screen_request"
    private const val NOTIFICATION_ID = 9101

    fun show(context: Context, pcName: String) {
        val nm = context.getSystemService(NotificationManager::class.java) ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
                PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        nm.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "Second screen",
                NotificationManager.IMPORTANCE_HIGH,
            ).apply {
                description = "Requests to show this PC screen on this phone"
            }
        )
        val tap = PendingIntent.getActivity(
            context,
            NOTIFICATION_ID,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val name = pcName.ifBlank { context.getString(R.string.your_pc) }
        val title = "Second screen"
        val body = "$name wants to show its screen on this phone"
        val n = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(body)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setAutoCancel(true)
            .setContentIntent(tap)
            // Bring the Second screen section up over the lock screen when
            // the PC presses Start, not just on a tap.
            .setFullScreenIntent(tap, true)
            .build()
        nm.notify(NOTIFICATION_ID, n)
    }

    fun cancel(context: Context) {
        val nm = context.getSystemService(NotificationManager::class.java) ?: return
        nm.cancel(NOTIFICATION_ID)
    }
}
