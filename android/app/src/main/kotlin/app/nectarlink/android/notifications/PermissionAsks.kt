// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.notifications

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * A paired PC asks the user to allow something on this phone (`perm.ask`,
 * docs/protocol/v0.md §7.5): its power level, an Android permission, or one
 * of this phone's switches for that PC. Nothing changes by itself: a
 * notification opens the place where the user allows it.
 */
object PermissionAsks {
    /** What this phone offers PCs so they can ask (docs/protocol/capabilities.md). */
    const val CAPABILITY = "perm.ask"
    /** On MainActivity's intent: the [GuideHighlightTarget] name to open. */
    const val EXTRA_OPEN_TARGET = "open_permission_target"
    /** The row in Settings that allows it, so Settings lands on that row. */
    const val EXTRA_OPEN_ROW = "open_permission_row"
    /** The PC that asked, for asks about what that PC may do. */
    const val EXTRA_OPEN_PC = "open_permission_pc"
    private const val CHANNEL = "permission_asks"
    private const val TAG = "permission_ask"

    /** Where an ask's notification leads: the place, its row, and the PC that asked. */
    data class Ask(val target: GuideHighlightTarget, val row: String? = null, val pcId: String? = null)

    private val _open = MutableStateFlow<Ask?>(null)

    /** Where to go, asked by a notification. */
    val open: StateFlow<Ask?> = _open

    fun requestOpen(ask: Ask) {
        _open.value = ask
    }

    fun opened() {
        _open.value = null
    }

    /** Where the user allows [what], or null for something this app doesn't know. */
    fun targetFor(what: String): GuideHighlightTarget? = when {
        what == "power" -> GuideHighlightTarget.SETTINGS_CONTROL
        what.startsWith("allow:") -> GuideHighlightTarget.SETTINGS_DEVICES
        else -> when (what.removePrefix("permission:").takeIf { what.startsWith("permission:") }) {
            "notification_access" -> GuideHighlightTarget.SETTINGS_NOTIFICATIONS
            "phone", "contacts", "sms" -> GuideHighlightTarget.SETTINGS_CALLS_CONTACTS
            "photos", "storage" -> GuideHighlightTarget.SETTINGS_PHOTOS_STORAGE
            "dnd_access", "write_settings" -> GuideHighlightTarget.SETTINGS_CONTROL
            "camera", "microphone" -> GuideHighlightTarget.HOME_SETUP_PERMISSIONS
            else -> null
        }
    }

    /**
     * The row in Settings where the user allows [what], so Settings lands on it, or null to
     * land on the place [targetFor] gives. The Play build has no All files access row, so
     * storage lands on its picked folders.
     */
    fun rowFor(what: String, play: Boolean = app.nectarlink.android.BuildConfig.PLAY): String? = when {
        what == "power" -> "power.levels"
        else -> when (what.removePrefix("permission:").takeIf { what.startsWith("permission:") }) {
            "notification_access" -> "perm.notif"
            "phone" -> "perm.calls"
            "contacts" -> "perm.contacts"
            "sms" -> "perm.sms"
            "photos" -> "perm.photos"
            "storage" -> if (play) "files.folders" else "perm.files"
            "dnd_access" -> "perm.dnd"
            "write_settings" -> "perm.brightness"
            else -> null
        }
    }

    /** Shows [pcName]'s ask; false if it's unknown or notifications are off. */
    fun show(context: Context, pcId: String, pcName: String, what: String): Boolean {
        val target = targetFor(what) ?: return false
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_permission_asks), NotificationManager.IMPORTANCE_HIGH),
        )
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val (title, text) = when {
            what == "power" -> R.string.permission_ask_power_title to R.string.permission_ask_power_text
            what.startsWith("allow:") -> R.string.permission_ask_allow_title to R.string.permission_ask_allow_text
            else -> R.string.permission_ask_permission_title to R.string.permission_ask_permission_text
        }
        val open = PendingIntent.getActivity(
            context,
            (pcId + what).hashCode(),
            Intent(context, MainActivity::class.java)
                .putExtra(EXTRA_OPEN_TARGET, target.name)
                .putExtra(EXTRA_OPEN_ROW, rowFor(what))
                .putExtra(EXTRA_OPEN_PC, pcId)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(title, from))
            .setContentText(context.getString(text))
            .setStyle(NotificationCompat.BigTextStyle().bigText(context.getString(text)))
            .setContentIntent(open)
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .build()
        return runCatching { NotificationManagerCompat.from(context).notify(TAG, pcId.hashCode(), notification) }.isSuccess
    }
}
