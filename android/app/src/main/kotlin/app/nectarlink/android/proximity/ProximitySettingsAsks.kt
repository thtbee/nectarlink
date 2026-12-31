// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.proximity

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.notifications.questionUri
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * A PC's "Ask on phone" (#862): its Settings show this phone's away limits
 * read-only, since only the phone may change them. The phone opens Settings
 * at "When you're away from <PC>": at once while NectarLink is in front,
 * else from a quiet notification.
 */
object ProximitySettingsAsks {
    private const val CHANNEL = "proximity_asks"
    private const val TAG = "proximity_settings_ask"

    /** On MainActivity's intent: open Settings at this PC's away limits. */
    const val EXTRA_OPEN_PC = "open_proximity_pc"

    private val limiter = RepeatLimiter(REPEAT_MS)
    private val _open = MutableStateFlow<String?>(null)

    /** A PC whose away limits Settings should show, until [opened]. */
    val open: StateFlow<String?> = _open.asStateFlow()

    fun requestOpen(pcId: String) {
        _open.value = pcId
    }

    fun opened() {
        _open.value = null
    }

    /** PC [pcId] asked; at most once per [REPEAT_MS] for each PC. */
    fun asked(context: Context, pcId: String, pcName: String) {
        if (!limiter.allow(pcId, android.os.SystemClock.elapsedRealtime())) return
        if (ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
            requestOpen(pcId)
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_proximity_asks), NotificationManager.IMPORTANCE_LOW),
        )
        val name = pcName.ifBlank { context.getString(R.string.your_pc) }
        val open = PendingIntent.getActivity(
            context,
            pcId.hashCode(),
            Intent(context, app.nectarlink.android.ui.MainActivity::class.java)
                .setData(questionUri("away-settings", pcId))
                .putExtra(EXTRA_OPEN_PC, pcId)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val title = context.getString(R.string.proximity_settings_asked, name)
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setStyle(NotificationCompat.BigTextStyle().bigText(title))
            .setContentIntent(open)
            .setAutoCancel(true)
            .setTimeoutAfter(TIMEOUT_MS)
            .setGroup(ownGroup(TAG, pcId))
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, pcId.hashCode(), notification) }
    }

    /** Clears the notification for [pcId], once its settings are open. */
    fun dismiss(context: Context, pcId: String) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode()) }
    }

    /** One ask per PC in this long. */
    const val REPEAT_MS = 10_000L
    private const val TIMEOUT_MS = 10 * 60_000L
}

/** Lets one event per key through every [periodMs]. */
class RepeatLimiter(private val periodMs: Long) {
    private val last = HashMap<String, Long>()

    @Synchronized
    fun allow(key: String, nowMs: Long): Boolean {
        val before = last[key]
        if (before != null && nowMs - before in 0 until periodMs) return false
        last[key] = nowMs
        return true
    }
}
