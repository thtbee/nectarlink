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
import app.nectarlink.core.Battery
import java.util.concurrent.ConcurrentHashMap

/**
 * A laptop's battery running low, said on the phone, the way the PC already
 * says it about the phone. Once per discharge: it's said again only after the
 * laptop was plugged in or charged back up a bit. Its own notification
 * channel, so it can be turned off in Android's settings.
 */
object PcBatteryAlerts {
    private const val CHANNEL = "pc_battery"
    private const val TAG = "pc_battery"

    /** At or below this, unplugged, a laptop's battery is low (the PC's own default for phones). */
    internal const val LOW_AT = 15

    /** How far above [LOW_AT] it has to charge before a new low is news. */
    internal const val RECOVERY = 10

    /** The PCs whose low battery was already said, until they charge. */
    private val told = ConcurrentHashMap.newKeySet<String>()

    /** What to do with a battery report. */
    internal enum class Action { Alert, Clear, Nothing }

    /**
     * The rule, kept apart for tests: low and not said yet alerts; plugged in
     * or charged past [LOW_AT] + [RECOVERY] clears, so the next low is said again.
     */
    internal fun decide(level: Int, powered: Boolean, alreadyTold: Boolean): Action = when {
        powered || level >= LOW_AT + RECOVERY -> if (alreadyTold) Action.Clear else Action.Nothing
        level <= LOW_AT && !alreadyTold -> Action.Alert
        else -> Action.Nothing
    }

    /** A PC [id] named [name] reported [battery]. Phones and tablets don't come here. */
    fun onBattery(context: Context, id: String, name: String, battery: Battery) {
        val powered = battery.charging || battery.plugged != null
        when (decide(battery.level.toInt(), powered, id in told)) {
            Action.Alert -> {
                told += id
                show(context, id, name, battery.level.toInt())
            }
            Action.Clear -> {
                told -= id
                runCatching { NotificationManagerCompat.from(context).cancel(TAG, id.hashCode()) }
            }
            Action.Nothing -> Unit
        }
    }

    /** The PC was unpaired: forget it, and take its warning away. */
    fun forget(context: Context, id: String) {
        told -= id
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, id.hashCode()) }
    }

    private fun show(context: Context, id: String, name: String, level: Int) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_pc_battery), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val open = PendingIntent.getActivity(
            context,
            id.hashCode(),
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.pc_battery_low_title, name))
            .setContentText(context.getString(R.string.pc_battery_low_text, level))
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, id.hashCode(), notification) }
    }
}
