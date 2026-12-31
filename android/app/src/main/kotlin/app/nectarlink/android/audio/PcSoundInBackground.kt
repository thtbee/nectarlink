// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.audio

import android.Manifest
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.core.SystemRing
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.tasks.TaskReminders
import app.nectarlink.android.ui.MainActivity

/**
 * Android 17 mutes the PC's sound here until NectarLink was on the screen once since the phone
 * restarted or the app was updated ([ConnectionService.startedOnScreen]). A notification says
 * so, and a tap on it opens the app, which is all it takes.
 */
internal object PcSoundInBackground {
    private const val TAG = "pc_sound_background"
    private const val NOTIFICATION_ID = 1

    /** The PC's sound plays here, or stopped. */
    fun onPlaying(context: Context, playing: Boolean) {
        if (!playing) return clear(context)
        // The app's own start is what counts, so nothing is asked of the volume after it.
        if (ConnectionService.startedOnScreen || ConnectionService.isProcessInForeground()) return
        val audio = context.getSystemService(AudioManager::class.java) ?: return
        val muted = isMuted(
            Build.VERSION.SDK_INT,
            ignoresVolume = SystemRing.isMuted(audio, AudioManager.STREAM_MUSIC),
            exactAlarms = TaskReminders.exact(context),
            assist = InputService.running,
        )
        if (muted) tell(context)
    }

    /**
     * With exact alarms allowed, Android takes the volume from the app and still mutes all but
     * alarms, so the volume doesn't tell. Assist lets the app be heard.
     */
    internal fun isMuted(sdk: Int, ignoresVolume: Boolean, exactAlarms: Boolean, assist: Boolean): Boolean =
        ignoresVolume || (sdk >= Build.VERSION_CODES.CINNAMON_BUN && exactAlarms && !assist)

    fun clear(context: Context) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, NOTIFICATION_ID) }
    }

    private fun tell(context: Context) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        PcMedia.createChannel(context)
        val notification = NotificationCompat.Builder(context, PcMedia.CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.pc_sound_muted_title))
            .setContentText(context.getString(R.string.pc_sound_muted_chip))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, NOTIFICATION_ID, notification) }
    }
}
