// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mic

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.notifications.questionUri
import app.nectarlink.android.ui.finishOverlay

/**
 * A PC asking for this phone's microphone (`mic.start`). The microphone only turns on when
 * the user taps: the notification (or the card on Home) opens [MicStartActivity], which asks
 * for the microphone permission if needed and starts [MicService] from the foreground, as
 * Android requires. Not now, or swiping the notification away, tells the PC ([MicDeclineReceiver]).
 */
object MicRequests {
    private const val CHANNEL = "mic_requests"
    private const val TAG = "mic_req"
    private const val REQUEST_TIMEOUT_MS = 2 * 60 * 1000L

    /** Shows the request; false if notifications are off. */
    fun show(context: Context, pcId: String, pcName: String): Boolean {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_mic_requests), NotificationManager.IMPORTANCE_HIGH),
        )
        val start = PendingIntent.getActivity(
            context,
            pcId.hashCode(),
            MicStartActivity.intent(context, pcId).setData(questionUri("mic", pcId)),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val decline = PendingIntent.getBroadcast(
            context,
            pcId.hashCode(),
            Intent(context, MicDeclineReceiver::class.java).setData(questionUri("mic", pcId)).putExtra(MicStartActivity.EXTRA_PC, pcId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.mic_request_title, from))
            .setContentText(context.getString(R.string.mic_request_text))
            .setContentIntent(start)
            .addAction(0, context.getString(R.string.mic_request_start), start)
            .addAction(0, context.getString(R.string.action_not_now), decline)
            .setDeleteIntent(decline)
            .setAutoCancel(true)
            .setTimeoutAfter(REQUEST_TIMEOUT_MS)
            // Not a call: a request the user answers (calls are the only CATEGORY_CALL).
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setGroup(ownGroup(TAG, pcId))
            .build()
        return runCatching { NotificationManagerCompat.from(context).notify(TAG, pcId.hashCode(), notification) }.isSuccess
    }

    fun dismiss(context: Context, pcId: String) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode()) }
    }
}

/** Starts the microphone for a PC after the user tapped its request; shows nothing itself. */
class MicStartActivity : ComponentActivity() {
    private var pcId: String? = null

    private val permission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        pcId?.let { pc ->
            // Declined: the PC hears the microphone is off instead of waiting it out.
            if (granted) MicService.start(this, pc) else (application as NectarlinkApplication).core.micStop(pc)
        }
        finishOverlay()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pc = intent.getStringExtra(EXTRA_PC)
        // The rotation of a permission prompt already open isn't a new answer.
        val byPc = savedInstanceState == null && app.nectarlink.android.mirror.PcInput.answeredByPc(this)
        if (pc == null || byPc) {
            finishOverlay()
            return
        }
        pcId = pc
        (application as NectarlinkApplication).core.clearMicRequest(pc)
        if (MicService.hasPermission(this)) {
            MicService.start(this, pc)
            finishOverlay()
        } else if (savedInstanceState == null) {
            permission.launch(Manifest.permission.RECORD_AUDIO)
        }
    }

    companion object {
        const val EXTRA_PC = "mic_pc"
        internal const val LAUNCH_FLAGS =
            Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS

        fun intent(context: Context, pcId: String): Intent = Intent(context, MicStartActivity::class.java)
            .putExtra(EXTRA_PC, pcId)
            .addFlags(LAUNCH_FLAGS)
    }
}

/** Not now on a PC's microphone request, or the request swiped away: the PC stops waiting. */
class MicDeclineReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pc = intent.getStringExtra(MicStartActivity.EXTRA_PC) ?: return
        (context.applicationContext as NectarlinkApplication).core.declineMicRequest(pc)
    }
}
