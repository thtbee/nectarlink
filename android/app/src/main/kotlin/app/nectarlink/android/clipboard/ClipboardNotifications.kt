// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.Manifest
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.links.LinkNotifications
import app.nectarlink.android.notifications.questionUri
import java.util.concurrent.Executors

/**
 * Silent notification for images copied from a paired device (#1361): offers a one-tap
 * **Save** action when automatic saving is off, or a tap-to-open **Saved to Photos**
 * confirmation when automatic saving (or tapping Save) has written the image to storage.
 */
object ClipboardNotifications {
    internal const val TAG = "clip_image"
    internal const val NOTIFICATION_ID = 0x434C494D // "CLIM"
    internal const val ACTION_SAVE_IMAGE = "app.nectarlink.action.SAVE_CLIPBOARD_IMAGE"
    internal const val EXTRA_FILE_NAME = "file_name"
    internal const val EXTRA_MIME = "mime"
    internal const val EXTRA_PC_NAME = "pc_name"
    private const val SAVED_TIMEOUT_MS = 10_000L

    private val saveExecutor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "nectarlink-clip-save").apply { isDaemon = true }
    }

    /**
     * Posts a silent notification with a **Save** action for a received clipboard image.
     * Returns `false` if notification permission is missing or posting fails.
     */
    fun showSavePrompt(
        context: Context,
        pcName: String,
        cachedFileName: String,
        mime: String,
    ): Boolean {
        if (!canPost(context)) return false
        LinkNotifications.createChannel(context)
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val saveIntent = Intent(context, SaveReceiver::class.java)
            .setAction(ACTION_SAVE_IMAGE)
            .setData(questionUri("clip-image", cachedFileName))
            .putExtra(EXTRA_FILE_NAME, cachedFileName)
            .putExtra(EXTRA_MIME, mime)
            .putExtra(EXTRA_PC_NAME, pcName)
        val savePending = runCatching {
            PendingIntent.getBroadcast(
                context,
                NOTIFICATION_ID,
                saveIntent,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }.getOrNull() ?: return false

        val notification = NotificationCompat.Builder(context, LinkNotifications.CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.clip_image_received_from, from))
            .setContentText(context.getString(R.string.clip_image_save_prompt))
            .setContentIntent(savePending)
            .addAction(0, context.getString(R.string.clipboard_history_save), savePending)
            .setSilent(true)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_RECOMMENDATION)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .build()
        return notifySafely(context, notification)
    }

    /**
     * Posts (or updates) a silent confirmation after a clipboard image has been saved
     * to Photos, with tap-to-open.
     */
    fun showSaved(
        context: Context,
        pcName: String,
        savedUri: Uri,
        mime: String,
    ): Boolean {
        if (!canPost(context)) return false
        LinkNotifications.createChannel(context)
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val viewIntent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(savedUri, mime)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        val openPending = runCatching {
            PendingIntent.getActivity(
                context,
                NOTIFICATION_ID + 1,
                Intent.createChooser(viewIntent, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }.getOrNull() ?: return false

        val notification = NotificationCompat.Builder(context, LinkNotifications.CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.clip_image_received_from, from))
            .setContentText(context.getString(R.string.clipboard_saved_to_photos))
            .setContentIntent(openPending)
            .addAction(0, context.getString(R.string.clip_action_open), openPending)
            .setSilent(true)
            .setAutoCancel(true)
            .setTimeoutAfter(SAVED_TIMEOUT_MS)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .build()
        return notifySafely(context, notification)
    }

    fun dismiss(context: Context) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, NOTIFICATION_ID) }
    }

    private fun canPost(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED

    private fun notifySafely(context: Context, notification: android.app.Notification): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        return runCatching {
            NotificationManagerCompat.from(context).notify(TAG, NOTIFICATION_ID, notification)
        }.isSuccess
    }

    /** Handles tapping **Save** on a received clipboard image notification. */
    class SaveReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action != ACTION_SAVE_IMAGE) return
            val fileName = intent.getStringExtra(EXTRA_FILE_NAME) ?: return
            val mime = intent.getStringExtra(EXTRA_MIME)
            val pcName = intent.getStringExtra(EXTRA_PC_NAME).orEmpty()
            val appContext = context.applicationContext
            val pending = goAsync()
            saveExecutor.execute {
                try {
                    val saved = ClipboardSaver.saveCachedImage(appContext, fileName, mime)
                    if (saved != null) {
                        val shown = showSaved(appContext, pcName, saved.uri, saved.mime)
                        if (!shown) {
                            showToast(appContext, R.string.clipboard_saved_to_photos)
                        }
                    } else {
                        dismiss(appContext)
                        showToast(appContext, R.string.clipboard_save_failed)
                    }
                } finally {
                    pending.finish()
                }
            }
        }

        private fun showToast(context: Context, resId: Int) {
            Handler(Looper.getMainLooper()).post {
                runCatching { Toast.makeText(context, resId, Toast.LENGTH_SHORT).show() }
            }
        }
    }
}
