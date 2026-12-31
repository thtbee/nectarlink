// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ContentResolver
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.core.app.NotificationManagerCompat
import androidx.core.net.toUri
import app.nectarlink.android.R
import app.nectarlink.android.service.ConnectionService

/**
 * Android 17 mutes an app that plays sound in the background from a service Android started by
 * itself, after a restart or an update, and says nothing: the player goes on as if it were
 * heard. Then Android rings for the app, through the sound of the ringing notification's channel.
 */
internal object SystemRing {
    private const val TAG = "Ringer"
    /** A picked sound has a channel of its own, `ringing_alarm:<sound>`: a channel's sound can't be changed. */
    private const val CHANNEL_SYSTEM_RING = "ringing_alarm"

    /**
     * Whether Android ignores what this app does to [stream] now. It ignores volume changes by
     * the same rule as sound, and those can be read back: one step off and back again.
     */
    fun isMuted(audio: AudioManager, stream: Int): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.CINNAMON_BUN || audio.isVolumeFixed) return false
        return runCatching {
            ignoresVolume(
                min = audio.getStreamMinVolume(stream),
                get = { audio.getStreamVolume(stream) },
                set = { audio.setStreamVolume(stream, it, 0) },
            )
        }.getOrDefault(false)
    }

    /** Whether [set] does nothing. Leaves the volume as it was; at 0 (Do Not Disturb) it can't tell. */
    internal fun ignoresVolume(min: Int, get: () -> Int, set: (Int) -> Unit): Boolean {
        val before = get()
        if (before <= 0) return false
        set(if (before > min) before - 1 else before + 1)
        if (get() == before) return true
        set(before)
        return false
    }

    /** The channel that rings with the [picked] sound, or null when its notification couldn't be heard. */
    fun channel(context: Context, picked: String?): String? {
        if (!ConnectionService.runningInForeground) return null
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return null
        val manager = context.getSystemService(NotificationManager::class.java) ?: return null
        val sound = picked?.toUri()?.takeIf { canOpen(context, it) }
        // Android refuses a sound it doesn't let the app use: then the alarm sound rings.
        return (sound?.let { make(context, manager, it) } ?: make(context, manager, null))
            ?.takeIf { it.importance >= NotificationManager.IMPORTANCE_DEFAULT && it.sound != null }?.id
    }

    private fun make(context: Context, manager: NotificationManager, picked: Uri?): NotificationChannel? = runCatching {
        val id = channelId(picked?.toString())
        manager.createNotificationChannel(
            NotificationChannel(id, context.getString(R.string.channel_ringing), NotificationManager.IMPORTANCE_HIGH).apply {
                setSound(
                    picked ?: Settings.System.DEFAULT_ALARM_ALERT_URI,
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ALARM)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
                // The app vibrates itself: Android lets it.
                enableVibration(false)
            },
        )
        // Those of sounds picked before.
        manager.notificationChannels
            .filter { it.id != id && it.id.startsWith("$CHANNEL_SYSTEM_RING:") }
            .forEach { manager.deleteNotificationChannel(it.id) }
        manager.getNotificationChannel(id)
    }.onFailure { Log.w(TAG, "can't make the channel that rings", it) }.getOrNull()

    internal fun channelId(picked: String?): String =
        if (picked == null) CHANNEL_SYSTEM_RING else "$CHANNEL_SYSTEM_RING:${Integer.toHexString(picked.hashCode())}"

    /** A sound that's gone, or that Android keeps from the app, would be silent in a channel. */
    private fun canOpen(context: Context, sound: Uri): Boolean = sound.scheme == ContentResolver.SCHEME_CONTENT &&
        runCatching { context.contentResolver.openAssetFileDescriptor(sound, "r")?.use { true } == true }.getOrDefault(false)
}
