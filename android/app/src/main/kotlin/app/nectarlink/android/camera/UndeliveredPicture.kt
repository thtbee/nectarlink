// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.camera

import android.Manifest
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.ClipboardSaver
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * A photo or scan the PC asked for and didn't get: the camera screen is gone by then, and
 * nobody takes the same picture twice. It's kept in the gallery, and the phone says so.
 */
internal object UndeliveredPicture {
    private const val TAG = "undelivered_picture"

    suspend fun keep(context: Context, pcName: String, mime: String, data: ByteArray) {
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val saved = withContext(Dispatchers.IO) { ClipboardSaver.saveImage(context, mime, data) }
        val text = context.getString(
            if (saved != null) R.string.continuity_camera_kept else R.string.continuity_camera_lost,
            from,
        )
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            withContext(Dispatchers.Main) { Toast.makeText(context, text, Toast.LENGTH_LONG).show() }
            return
        }
        ContinuityCameraRequests.createChannel(context)
        val notification = NotificationCompat.Builder(context, ContinuityCameraRequests.CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.continuity_camera_not_sent))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_ERROR)
        if (saved != null) {
            val view = Intent(Intent.ACTION_VIEW)
                .setDataAndType(saved.uri, saved.mime)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            notification.setContentIntent(
                PendingIntent.getActivity(
                    context,
                    saved.displayName.hashCode(),
                    view,
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
        }
        runCatching {
            NotificationManagerCompat.from(context).notify(TAG, (saved?.displayName ?: from).hashCode(), notification.build())
        }
    }
}
