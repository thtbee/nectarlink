// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.camera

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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/** A paired PC asking this phone to capture a photo or scan a document (`camera.capture`). */
data class ContinuityCameraRequest(
    val pcId: String,
    val requestId: String,
    /** `"photo"` or `"scan"`. */
    val mode: String,
    val pcName: String,
)

/**
 * Coordinates Continuity Camera requests from paired PCs: launches
 * [ContinuityCameraActivity] directly when allowed, posts a high-priority
 * heads-up notification, and propagates cancellations from the PC so any open
 * capture screen closes cleanly. Not now, or swiping the notification away,
 * tells the PC ([ContinuityCameraDeclineReceiver]).
 *
 * Each PC has one request at a time. While the capture screen is open for one PC,
 * another's is refused, so a picture framed for the first never goes to the second.
 */
object ContinuityCameraRequests {
    internal const val CHANNEL = "continuity_camera_requests"
    private const val TAG = "continuity_camera_req"
    private const val REQUEST_TIMEOUT_MS = 2 * 60 * 1000L

    const val EXTRA_PC_ID = "continuity_pc_id"
    const val EXTRA_REQUEST_ID = "continuity_request_id"
    const val EXTRA_MODE = "continuity_mode"
    const val EXTRA_PC_NAME = "continuity_pc_name"

    private val _open = MutableStateFlow<Map<String, ContinuityCameraRequest>>(emptyMap())

    /** The requests waiting or on screen, by PC. */
    val open: StateFlow<Map<String, ContinuityCameraRequest>> = _open.asStateFlow()

    /** The PC the capture screen is open for. */
    @Volatile private var screenPc: String? = null

    /** Whether the capture screen is taken by another PC than [pcId]. */
    fun busyFor(pcId: String): Boolean = screenPc.let { it != null && it != pcId && it in _open.value }

    /** The capture screen opens for [pcId]; false when it's open for another PC, which keeps it. */
    @Synchronized
    fun takeScreen(pcId: String): Boolean {
        if (busyFor(pcId)) return false
        screenPc = pcId
        return true
    }

    @Synchronized
    fun leaveScreen(pcId: String) {
        if (screenPc == pcId) screenPc = null
    }

    fun isOpen(pcId: String, requestId: String): Boolean = _open.value[pcId]?.requestId == requestId

    /** Adds [request]; false while the capture screen is open for another PC. */
    @Synchronized
    internal fun add(request: ContinuityCameraRequest): Boolean {
        if (busyFor(request.pcId)) return false
        _open.update { it + (request.pcId to request) }
        return true
    }

    fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                context.getString(R.string.channel_camera_requests),
                NotificationManager.IMPORTANCE_HIGH,
            ),
        )
    }

    /**
     * Handles an incoming `camera.capture` request from `pcId`: updates active
     * state, starts [ContinuityCameraActivity] when foregrounded, and posts a
     * heads-up notification. False when it wasn't taken.
     */
    fun show(
        context: Context,
        pcId: String,
        requestId: String,
        mode: String,
        pcName: String,
    ): Boolean {
        val cleanMode = if (mode == "scan") "scan" else "photo"
        val fromName = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val req = ContinuityCameraRequest(
            pcId = pcId,
            requestId = requestId,
            mode = cleanMode,
            pcName = fromName,
        )
        if (!add(req)) return false

        val about = questionUri("camera", pcId, requestId, cleanMode)
        val openIntent = Intent(context, ContinuityCameraActivity::class.java).apply {
            data = about
            putExtra(EXTRA_PC_ID, pcId)
            putExtra(EXTRA_REQUEST_ID, requestId)
            putExtra(EXTRA_MODE, cleanMode)
            putExtra(EXTRA_PC_NAME, fromName)
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                Intent.FLAG_ACTIVITY_CLEAR_TOP
        }

        // Launch directly if the app is currently foregrounded or allowed to start activities.
        runCatching { context.startActivity(openIntent) }

        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
        ) {
            createChannel(context)
            val openPending = PendingIntent.getActivity(
                context,
                requestId.hashCode(),
                openIntent,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val decline = PendingIntent.getBroadcast(
                context,
                requestId.hashCode(),
                Intent(context, ContinuityCameraDeclineReceiver::class.java)
                    .setData(about)
                    .putExtra(EXTRA_PC_ID, pcId)
                    .putExtra(EXTRA_REQUEST_ID, requestId),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val title = if (cleanMode == "scan") {
                context.getString(R.string.continuity_camera_request_scan_title, fromName)
            } else {
                context.getString(R.string.continuity_camera_request_photo_title, fromName)
            }
            val text = if (cleanMode == "scan") {
                context.getString(R.string.continuity_camera_request_scan_text)
            } else {
                context.getString(R.string.continuity_camera_request_photo_text)
            }
            val notification = NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(openPending)
                .addAction(0, context.getString(R.string.action_not_now), decline)
                // Swiped away, or timed out.
                .setDeleteIntent(decline)
                .setAutoCancel(true)
                .setTimeoutAfter(REQUEST_TIMEOUT_MS)
                // Not a call: a request the user answers (calls are the only CATEGORY_CALL).
                .setCategory(NotificationCompat.CATEGORY_STATUS)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setGroup(ownGroup(TAG, pcId))
                .build()
            runCatching {
                NotificationManagerCompat.from(context).notify(TAG, pcId.hashCode(), notification)
            }
        }
        return true
    }

    /** Called when the PC cancels an active `camera.capture` request. */
    fun cancelFromPc(context: Context, pcId: String, requestId: String) {
        NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())
        _open.update { open ->
            val current = open[pcId]
            if (current != null && (requestId.isEmpty() || current.requestId == requestId)) open - pcId else open
        }
    }

    /** Dismisses the heads-up notification once the activity opens or completes. */
    fun dismissNotification(context: Context, pcId: String) {
        NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())
    }

    /** Forgets a request when the phone finishes or cancels its capture. */
    fun clear(pcId: String, requestId: String) {
        _open.update { open -> if (open[pcId]?.requestId == requestId) open - pcId else open }
    }
}

/** Not now on a PC's photo or scan request, or the request swiped away or timed out: the PC stops waiting. */
class ContinuityCameraDeclineReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pc = intent.getStringExtra(ContinuityCameraRequests.EXTRA_PC_ID) ?: return
        val request = intent.getStringExtra(ContinuityCameraRequests.EXTRA_REQUEST_ID) ?: return
        ContinuityCameraRequests.cancelFromPc(context, pc, request)
        (context.applicationContext as NectarlinkApplication).core
            .cancelCameraCapture(pc, request, context.getString(R.string.continuity_camera_cancelled))
    }
}
