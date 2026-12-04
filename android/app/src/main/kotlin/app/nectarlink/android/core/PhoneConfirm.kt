// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import android.Manifest
import android.app.ActivityManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.companion.PcCompanion

/**
 * What a PC asks for that Android confirms on the phone in the Google Play
 * build, where uninstalling and deleting need a yes on the device itself:
 * Android's own uninstall dialog for an app, and its "Move to trash?" for
 * photos and videos. The dialog opens straight away when Android lets
 * NectarLink open a screen now (it's in front, or the PC is its companion
 * device); a notification waits for a tap either way, since Android drops a
 * blocked start without a word.
 */
internal object PhoneConfirm {
    // The "Requests to allow" channel, shared with a PC's other asks (PermissionAsks).
    private const val CHANNEL = "permission_asks"
    /** The notifications' tag; the trash request screen clears its own with it. */
    const val TAG = "phone_confirm"
    /** The trash request screen's extra: its notification's ID, to clear when it opens. */
    const val EXTRA_NOTIFICATION = "notification"
    private const val TIMEOUT_MS = 2 * 60 * 1000L

    /** Android's uninstall dialog for [pkg] ([label]), which [pcName] asked for. */
    fun uninstall(context: Context, pcName: String, pkg: String, label: String) {
        val dialog = Intent(Intent.ACTION_DELETE, Uri.fromParts("package", pkg, null))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ask(
            context,
            key = "uninstall:$pkg",
            intent = dialog,
            title = context.getString(R.string.confirm_uninstall_title, label),
            text = context.getString(R.string.confirm_uninstall_text, pcName),
        )
    }

    /** Clears the ask for [pkg] once it's gone. */
    fun uninstalled(context: Context, pkg: String) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, "uninstall:$pkg".hashCode()) }
    }

    /** Android's "Move to trash?" for [uris] (photos and videos), which [pcName] asked for. Android 11+. */
    fun trash(context: Context, pcName: String, uris: List<Uri>) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || uris.isEmpty()) return
        ask(
            context,
            key = "trash:${uris.hashCode()}",
            intent = trashIntent(context, uris),
            title = context.getString(R.string.confirm_trash_title),
            text = context.getString(R.string.confirm_trash_text, pcName),
        )
    }

    /** Opens the Play build's `photos.TrashRequestActivity` (src/play), which only it declares. */
    private fun trashIntent(context: Context, uris: List<Uri>): Intent =
        Intent().setClassName(context, "app.nectarlink.android.photos.TrashRequestActivity")
            .putStringArrayListExtra("uris", ArrayList(uris.map(Uri::toString)))
            .putExtra(EXTRA_NOTIFICATION, "trash:${uris.hashCode()}".hashCode())
            // Each ask its own: a second one doesn't land in the first's open screen.
            .setData(Uri.fromParts("nectarlink-trash", uris.hashCode().toString(), null))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NEW_DOCUMENT)

    private fun ask(context: Context, key: String, intent: Intent, title: String, text: String) {
        // In front, the dialog surely opens: nothing to tap later. As the PC's companion
        // app it may open too, but Android can drop that start without a word, so the
        // notification still comes.
        if (inFront() && runCatching { context.startActivity(intent) }.isSuccess) return
        if (PcCompanion.isAssociated(context)) runCatching { context.startActivity(intent) }
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED &&
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
        ) {
            return
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_permission_asks), NotificationManager.IMPORTANCE_HIGH),
        )
        val tap = PendingIntent.getActivity(
            context,
            key.hashCode(),
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(tap)
            .setAutoCancel(true)
            .setTimeoutAfter(TIMEOUT_MS)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, key.hashCode(), notification) }
    }

    private fun inFront(): Boolean = runCatching {
        val state = ActivityManager.RunningAppProcessInfo()
        ActivityManager.getMyMemoryState(state)
        state.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }.getOrDefault(false)
}
