// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import android.Manifest
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.links.LinkNotifications
import app.nectarlink.android.mirror.MirrorRequests
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.notifications.questionUri
import app.nectarlink.android.ui.watch.WatchActivity
import app.nectarlink.core.WatchFileOffer

/**
 * Play on phone: a PC offers to stream what one of its players plays, or a video file for the
 * phone to play itself. Android doesn't let an
 * app in the background open a screen, so the offer waits in a notification (on the links
 * channel, as links from the PC do); with NectarLink in front, the Watch screen opens at once.
 */
object WatchOffers {
    private const val TAG = "watch"

    /** Shows the offer; false if notifications are off and it couldn't open either. */
    fun show(
        context: Context,
        pcId: String,
        pcName: String,
        player: String,
        title: String?,
        file: WatchFileOffer? = null,
    ): Boolean {
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val watch = WatchActivity.intent(context, pcId, from, player, title, file)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        // Allowed only while NectarLink is in front. Otherwise Android ignores it without
        // a word, and the PC would hear that the phone shows an offer nobody can see.
        val opened = MirrorRequests.inForeground(context) && runCatching { context.startActivity(watch) }.isSuccess
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return opened
        }
        val open = PendingIntent.getActivity(
            context,
            0,
            Intent(watch).setData(questionUri("watch", pcId, player)),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val text = title?.takeIf { it.isNotBlank() } ?: file?.name ?: context.getString(R.string.watch_offer_untitled)
        val notification = NotificationCompat.Builder(context, LinkNotifications.CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.watch_offer_title, from))
            .setContentText(text)
            .setContentIntent(open)
            .addAction(0, context.getString(R.string.watch_offer_action), open)
            .setAutoCancel(true)
            .setTimeoutAfter(OFFER_MS)
            .setCategory(NotificationCompat.CATEGORY_RECOMMENDATION)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setGroup(ownGroup(TAG, pcId))
            .build()
        val shown = runCatching {
            LinkNotifications.createChannel(context)
            NotificationManagerCompat.from(context).notify(TAG, pcId.hashCode(), notification)
        }.isSuccess
        return shown || opened
    }

    /** Takes the offer's notification away (the Watch screen opened). */
    fun dismiss(context: Context, pcId: String) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode()) }
    }

    /** As long as the PC keeps an offer open (docs/protocol/media.md §4). */
    private const val OFFER_MS = 10 * 60 * 1000L
}
