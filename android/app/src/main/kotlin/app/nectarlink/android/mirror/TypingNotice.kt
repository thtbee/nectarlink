// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R

/**
 * "Typing from <PC>" while a PC types on this phone without showing its screen, wherever the
 * phone is, with Stop typing. Home shows the same as a banner.
 */
internal object TypingNotice {
    private const val TAG = "typing"
    private const val EXTRA_PC = "pc"

    /** Shows one for each PC in [now], and takes away those only in [before]. */
    fun update(context: Context, before: Set<String>, now: Set<String>, nameOf: (String) -> String?) {
        val manager = NotificationManagerCompat.from(context)
        (before - now).forEach { manager.cancel(TAG, it.hashCode()) }
        (now - before).forEach { show(context, manager, it, nameOf(it).orEmpty().ifEmpty { context.getString(R.string.your_pc) }) }
    }

    /** Takes away what a NectarLink that Android stopped meanwhile left behind. */
    fun clearOld(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        runCatching { manager.activeNotifications.filter { it.tag == TAG }.forEach { manager.cancel(it.tag, it.id) } }
    }

    @SuppressLint("MissingPermission") // Without notifications, Home's banner is what shows.
    private fun show(context: Context, manager: NotificationManagerCompat, pcId: String, name: String) {
        MirrorService.createChannel(context)
        val stop = PendingIntent.getBroadcast(
            context,
            pcId.hashCode(),
            Intent(context, StopReceiver::class.java).putExtra(EXTRA_PC, pcId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, MirrorService.CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.keyboard_from_pc_banner, name))
            .setOngoing(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .addAction(0, context.getString(R.string.keyboard_stop), stop)
            .build()
        runCatching { manager.notify(TAG, pcId.hashCode(), notification) }
    }

    class StopReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val pc = intent.getStringExtra(EXTRA_PC) ?: return
            (context.applicationContext as NectarlinkApplication).core.stopKeyboardFromPc(pc)
        }
    }
}
