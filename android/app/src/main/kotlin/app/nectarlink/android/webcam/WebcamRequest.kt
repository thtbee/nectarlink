// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.webcam

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.notifications.questionUri
import app.nectarlink.android.ui.MainActivity

/** A PC asking for this phone's camera as a webcam (`webcam.start`). */
data class WebcamRequest(
    val pcId: String,
    val width: Int = 1280,
    val height: Int = 720,
    val fps: Int = 30,
    val bitrate: Int = 4_000_000,
    val camera: String = "back",
)

/**
 * Posts a high-priority notification when a paired PC asks to use this
 * phone's camera (`webcam.start`). Tapping the notification opens
 * [MainActivity] on the Webcam screen for that PC so the camera only turns
 * on with the user's explicit action. Not now, or swiping the notification away, tells the
 * PC ([WebcamDeclineReceiver]), which otherwise goes on waiting.
 */
object WebcamRequests {
    private const val CHANNEL = "webcam_requests"
    private const val TAG = "webcam_req"
    private const val REQUEST_TIMEOUT_MS = 2 * 60 * 1000L

    /**
     * One-time tokens for launches from this app's own request notification. MainActivity
     * is exported, so any app can send it the webcam extras; only a launch carrying a token
     * issued here may start the camera without a tap. Kept in memory: after a restart the
     * screen still opens, and the user starts the camera themselves.
     */
    private val autoStartTokens = java.util.Collections.synchronizedSet(mutableSetOf<String>())

    internal fun issueAutoStartToken(): String =
        java.util.UUID.randomUUID().toString().also { autoStartTokens += it }

    internal fun consumeAutoStartToken(token: String?): Boolean = token != null && autoStartTokens.remove(token)

    fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                context.getString(R.string.channel_webcam_requests),
                NotificationManager.IMPORTANCE_HIGH,
            ),
        )
    }

    /** Shows the request notification; returns true if shown. */
    fun show(context: Context, request: WebcamRequest, pcName: String): Boolean {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        createChannel(context)
        val openIntent = Intent(context, MainActivity::class.java).apply {
            // Other notifications about this PC open the same screen: this one only ever stands for the camera.
            data = questionUri("webcam", request.pcId)
            putExtra("webcam_pc", request.pcId)
            putExtra("webcam_height", request.height)
            putExtra("webcam_camera", request.camera)
            putExtra("webcam_auto_start", true)
            putExtra("webcam_token", issueAutoStartToken())
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val open = PendingIntent.getActivity(
            context,
            request.pcId.hashCode(),
            openIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val decline = PendingIntent.getBroadcast(
            context,
            request.pcId.hashCode(),
            Intent(context, WebcamDeclineReceiver::class.java).putExtra(WebcamDeclineReceiver.EXTRA_PC, request.pcId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val title = context.getString(
            R.string.webcam_request_title,
            pcName.ifEmpty { context.getString(R.string.your_pc) },
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(context.getString(R.string.webcam_request_text))
            .setContentIntent(open)
            .addAction(0, context.getString(R.string.webcam_start), open)
            .addAction(0, context.getString(R.string.action_not_now), decline)
            // Swiped away, or timed out.
            .setDeleteIntent(decline)
            .setAutoCancel(true)
            .setTimeoutAfter(REQUEST_TIMEOUT_MS)
            // Not a call: a request the user answers (calls are the only CATEGORY_CALL).
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setGroup(ownGroup(TAG, request.pcId))
            .build()
        return runCatching {
            NotificationManagerCompat.from(context).notify(TAG, request.pcId.hashCode(), notification)
        }.isSuccess
    }

    fun dismiss(context: Context, pcId: String) {
        NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())
    }
}

/** Not now on a PC's webcam request, or the request swiped away or timed out: the PC stops waiting. */
class WebcamDeclineReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pc = intent.getStringExtra(EXTRA_PC) ?: return
        (context.applicationContext as NectarlinkApplication).core.declineWebcamRequest(pc)
    }

    companion object {
        const val EXTRA_PC = "webcam_pc"
    }
}
