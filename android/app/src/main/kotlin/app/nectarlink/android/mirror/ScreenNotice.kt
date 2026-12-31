// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import app.nectarlink.android.R
import java.time.LocalDate

/**
 * The notification while a PC sees this phone's screen or its app windows. The first time
 * each day, for each PC, it comes up with a sound; after that it's quiet, for people whose
 * PC shows their phone all day.
 */
internal object ScreenNotice {
    const val CHANNEL = "screen_seen"
    private const val PREFS = "screen_seen"
    private const val DAY = "day"
    private const val PCS = "pcs"

    fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_screen_seen), NotificationManager.IMPORTANCE_HIGH),
        )
    }

    /** Whether one of [pcs] sees something here for the first time [today], which counts from now on. */
    @Synchronized
    fun firstToday(context: Context, pcs: Collection<String>, today: Long = LocalDate.now().toEpochDay()): Boolean {
        // Nobody would notice: the next one counts.
        if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return false
        val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val noticed = if (prefs.getLong(DAY, -1) == today) prefs.getStringSet(PCS, null).orEmpty().toSet() else emptySet()
        if (noticed.containsAll(pcs)) return false
        prefs.edit {
            putLong(DAY, today)
            putStringSet(PCS, noticed + pcs)
        }
        return true
    }

    /** A notification that comes up when [loud], counting the time [since] then. */
    fun builder(context: Context, loud: Boolean, since: Long): NotificationCompat.Builder =
        NotificationCompat.Builder(context, if (loud) CHANNEL else MirrorService.CHANNEL)
            .setSilent(!loud)
            .setPriority(if (loud) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_LOW)
            .setWhen(since)
            .setShowWhen(true)
            .setUsesChronometer(true)
}
