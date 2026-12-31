// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.ui.MainActivity
import java.util.concurrent.ConcurrentHashMap

typealias MirroredNotification = app.nectarlink.core.Notification

/**
 * Posts notifications mirrored from a paired PC (`notify.push` / `notify.list` / `notify.dismiss`)
 * into Android's system notification shade, and those of a paired phone or tablet
 * (`notify.posted`), on a channel of their own: dismissing one of those here dismisses it on
 * that device too.
 */
class PcNotificationPoster(context: Context) {
    private val context = context.applicationContext
    private val manager: NotificationManager? =
        this.context.getSystemService(NotificationManager::class.java)
    private val activeKeysByDevice = ConcurrentHashMap<String, MutableSet<String>>()

    init {
        val channel = NotificationChannel(
            CHANNEL_ID,
            this.context.getString(R.string.channel_pc_notifications),
            NotificationManager.IMPORTANCE_DEFAULT,
        )
        manager?.createNotificationChannel(channel)
        manager?.createNotificationChannel(
            NotificationChannel(
                PEER_CHANNEL_ID,
                this.context.getString(R.string.channel_peer_notifications),
                NotificationManager.IMPORTANCE_DEFAULT,
            ),
        )
        cancelUntagged()
    }

    /** Ones up to 0.1.7 posted have no tag, so nothing here would take them away again. */
    private fun cancelUntagged() {
        runCatching {
            manager?.activeNotifications.orEmpty()
                .filter { it.tag == null && it.notification.channelId in setOf(CHANNEL_ID, PEER_CHANNEL_ID) }
                .forEach { manager?.cancel(it.id) }
        }
    }

    /**
     * Posts [n] from [deviceId]. For a paired phone or tablet ([fromPeer]), it goes on the
     * peer channel, says which device it came from ([deviceName]), and dismissing it here
     * dismisses it there.
     */
    fun post(deviceId: String, n: MirroredNotification, fromPeer: Boolean = false, deviceName: String = "") {
        val nm = manager ?: return
        if (!canPostNotifications()) return
        val keys = activeKeysByDevice.getOrPut(deviceId) { ConcurrentHashMap.newKeySet() }
        keys.add(n.key)

        val tapIntent = runCatching {
            PendingIntent.getActivity(
                context,
                notificationId(deviceId, n.key),
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }.getOrNull()

        val fallback = if (fromPeer) deviceName else context.getString(R.string.your_pc)
        val title = n.title?.takeIf(String::isNotBlank) ?: n.appName.ifBlank { fallback }
        val body = n.text.orEmpty()
        val sub = if (fromPeer && deviceName.isNotBlank()) {
            listOf(n.appName, deviceName).filter(String::isNotBlank).joinToString(" · ")
        } else {
            n.appName
        }
        val builder = NotificationCompat.Builder(context, if (fromPeer) PEER_CHANNEL_ID else CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(body)
            .setSubText(sub.takeIf(String::isNotBlank))
            .setAutoCancel(true)
            .setSilent(n.silent)
            // A notification the PC updates (a download's progress) sounds once,
            // not on every update (#1101).
            .setOnlyAlertOnce(true)
            .setContentIntent(tapIntent)
        // Cleared here: the PC or phone it came from hears of it, so it doesn't
        // send it again when they reconnect (#705).
        runCatching {
            PendingIntent.getBroadcast(
                context,
                notificationId(deviceId, n.key),
                Intent(context, DismissReceiver::class.java)
                    .setData(questionUri("cleared", deviceId, n.key))
                    .putExtra(DismissReceiver.EXTRA_DEVICE, deviceId)
                    .putExtra(DismissReceiver.EXTRA_KEY, n.key),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }.getOrNull()?.let(builder::setDeleteIntent)

        if (body.length > 48) {
            builder.setStyle(NotificationCompat.BigTextStyle().bigText(body))
        }
        if (n.`when` > 0L) {
            builder.setWhen(n.`when`).setShowWhen(true)
        }
        n.icon?.let { iconBytes ->
            runCatching { decodeLargeIcon(iconBytes) }
                .getOrNull()
                ?.let(builder::setLargeIcon)
        }

        runCatching { nm.notify(tagOf(deviceId), notificationId(deviceId, n.key), builder.build()) }
    }

    fun cancel(deviceId: String, key: String) {
        activeKeysByDevice[deviceId]?.remove(key)
        runCatching { manager?.cancel(tagOf(deviceId), notificationId(deviceId, key)) }
    }

    fun reset(deviceId: String, items: List<MirroredNotification>, fromPeer: Boolean = false, deviceName: String = "") {
        val newKeys = items.map { it.key }.toSet()
        val previous = activeKeysByDevice[deviceId]?.toSet().orEmpty()
        for (removedKey in previous - newKeys) {
            runCatching { manager?.cancel(tagOf(deviceId), notificationId(deviceId, removedKey)) }
        }
        // What the PC shows now replaces what was known; the rest is gone.
        activeKeysByDevice[deviceId]?.retainAll(newKeys)
        // Also those from before this app last started: Android kept showing them.
        cancelShown(deviceId, keep = newKeys.mapTo(HashSet()) { notificationId(deviceId, it) })
        for (item in items) {
            post(deviceId, item, fromPeer, deviceName)
        }
    }

    fun cancelAll(deviceId: String) {
        for (key in activeKeysByDevice.remove(deviceId).orEmpty()) {
            runCatching { manager?.cancel(tagOf(deviceId), notificationId(deviceId, key)) }
        }
        cancelShown(deviceId, keep = emptySet())
    }

    /** Takes away what Android shows from [deviceId] but for the numbers in [keep]. */
    private fun cancelShown(deviceId: String, keep: Set<Int>) {
        val tag = tagOf(deviceId)
        runCatching {
            manager?.activeNotifications.orEmpty()
                .filter { it.tag == tag && it.id !in keep }
                .forEach { manager?.cancel(tag, it.id) }
        }
    }

    /** Keeps a device's notifications apart from NectarLink's own and from other devices': it picks the keys. */
    private fun tagOf(deviceId: String): String = "device:$deviceId"

    private fun notificationId(deviceId: String, key: String): Int =
        (deviceId + ":" + key).hashCode()

    private fun canPostNotifications(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
        return ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.POST_NOTIFICATIONS,
        ) == PackageManager.PERMISSION_GRANTED
    }

    companion object {
        const val CHANNEL_ID = "pc_notifications"
        const val PEER_CHANNEL_ID = "peer_notifications"

        /** Large icons are shown small; decoding one bigger than this only spends memory. */
        private const val ICON_PX = 256

        internal fun iconSampleSize(width: Int, height: Int): Int {
            var sample = 1
            while (maxOf(width, height) / (sample * 2) >= ICON_PX) sample *= 2
            return sample
        }

        /** Decodes a mirrored icon near its shown size: compressed size says nothing about its dimensions. */
        private fun decodeLargeIcon(bytes: ByteArray): android.graphics.Bitmap? {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            val options = BitmapFactory.Options().apply {
                inSampleSize = iconSampleSize(bounds.outWidth, bounds.outHeight)
            }
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        }
    }

    /** The user dismissed a paired phone's or tablet's notification here: dismiss it there. */
    class DismissReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val device = intent.getStringExtra(EXTRA_DEVICE) ?: return
            val key = intent.getStringExtra(EXTRA_KEY) ?: return
            (context.applicationContext as NectarlinkApplication).core.dismissPeerNotification(device, key)
        }

        companion object {
            const val EXTRA_DEVICE = "device"
            const val EXTRA_KEY = "key"
        }
    }
}
