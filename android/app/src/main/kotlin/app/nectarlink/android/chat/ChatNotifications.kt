// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.chat

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.widget.Toast
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.notifications.questionUri
import app.nectarlink.android.ui.MainActivity
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * A note from a paired device (#698) while its chat isn't on screen: a
 * notification with the device's name and what it wrote, one per device.
 * Tapping opens that chat; opening the chat clears it. Copy copies the newest
 * note without opening anything.
 */
object ChatNotifications {
    private const val CHANNEL = "chat"
    private const val TAG = "chat"

    /** On MainActivity's intent: open the chat with this device. */
    const val EXTRA_OPEN_CHAT = "open_chat"

    /** On [CopyReceiver]'s intent: the note to copy. */
    private const val EXTRA_NOTE = "note"

    /** The notes a notification shows at most, newest last. */
    private const val SHOWN_NOTES = 6

    /** The device whose chat is on screen now, while the app is in front. */
    @Volatile
    var onScreen: String? = null

    /** A note a notification shows, and when it came. */
    private data class Note(val id: String, val text: String, val at: Long)

    private val pending = HashMap<String, ArrayDeque<Note>>()

    private val _open = MutableStateFlow<String?>(null)

    /** A chat to open, asked by a notification. */
    val open: StateFlow<String?> = _open

    fun requestOpen(deviceId: String) {
        _open.value = deviceId
    }

    fun opened() {
        _open.value = null
    }

    /** Shows the note [noteId] with [text] from [deviceId], unless its chat is on screen. */
    fun show(context: Context, deviceId: String, deviceName: String, noteId: String, text: String) {
        if (onScreen == deviceId || !mayNotify(context)) return
        val notes = synchronized(pending) {
            val queue = pending.getOrPut(deviceId) { ArrayDeque() }
            queue.addLast(Note(noteId, text, System.currentTimeMillis()))
            while (queue.size > SHOWN_NOTES) queue.removeFirst()
            queue.toList()
        }
        post(context, deviceId, deviceName, notes, quiet = false)
    }

    /**
     * The device changed a note to [text], or deleted it (null). A notification that shows it
     * follows without a sound, and goes with its last note.
     */
    fun changed(context: Context, deviceId: String, deviceName: String, noteId: String, text: String?) {
        val notes = synchronized(pending) {
            val queue = pending[deviceId] ?: return
            val at = queue.indexOfFirst { it.id == noteId }
            if (at < 0) return
            if (text == null) queue.removeAt(at) else queue[at] = queue[at].copy(text = text)
            queue.toList()
        }
        if (notes.isEmpty()) cancel(context, deviceId) else post(context, deviceId, deviceName, notes, quiet = true)
    }

    private fun mayNotify(context: Context): Boolean =
        ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    // Checked first, in mayNotify.
    @SuppressLint("MissingPermission")
    private fun post(context: Context, deviceId: String, deviceName: String, notes: List<Note>, quiet: Boolean) {
        if (!mayNotify(context)) return
        createChannel(context)
        val name = deviceName.ifBlank { context.getString(R.string.your_pc) }
        val text = notes.last().text
        val device = Person.Builder().setName(name).setKey(deviceId).build()
        val style = NotificationCompat.MessagingStyle(
            Person.Builder().setName(context.getString(R.string.chat_you)).build(),
        )
        notes.forEach { style.addMessage(it.text, it.at, device) }
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(name)
            .setContentText(text)
            .setStyle(style)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setContentIntent(openChat(context, deviceId))
            .setDeleteIntent(cleared(context, deviceId))
            .addAction(R.drawable.ic_copy, context.getString(R.string.chat_action_copy), copy(context, deviceId, text))
            .setAutoCancel(true)
            .setOnlyAlertOnce(quiet)
            .setGroup(ownGroup(TAG, deviceId))
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, deviceId.hashCode(), notification) }
    }

    /** Clears the notification for [deviceId]'s chat. */
    fun cancel(context: Context, deviceId: String) {
        synchronized(pending) { pending.remove(deviceId) }
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, deviceId.hashCode()) }
    }

    /** Clears every chat's notification, also those an earlier run of the app left. */
    fun cancelAll(context: Context) {
        synchronized(pending) { pending.clear() }
        runCatching {
            val manager = context.getSystemService(NotificationManager::class.java)
            manager.activeNotifications.filter { it.tag == TAG }.forEach { manager.cancel(it.tag, it.id) }
        }
    }

    private fun cleared(context: Context, deviceId: String): PendingIntent = PendingIntent.getBroadcast(
        context,
        deviceId.hashCode(),
        Intent(context, ClearedReceiver::class.java).setData(questionUri("chat", deviceId)).putExtra(EXTRA_OPEN_CHAT, deviceId),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** The notification was swiped away: the next one doesn't show those notes again. */
    class ClearedReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val deviceId = intent.getStringExtra(EXTRA_OPEN_CHAT) ?: return
            synchronized(pending) { pending.remove(deviceId) }
        }
    }

    /** Each new note replaces the text the button copies: it's always the newest shown. */
    private fun copy(context: Context, deviceId: String, text: String): PendingIntent = PendingIntent.getBroadcast(
        context,
        deviceId.hashCode(),
        Intent(context, CopyReceiver::class.java).setData(questionUri("chat", deviceId)).putExtra(EXTRA_NOTE, text),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /**
     * Copy on a notification. Since Android 10 an app in the background can't read the
     * clipboard, but it can still write to it. [PhoneClipboard.write] marks the text as the
     * app's own, so clipboard sharing doesn't send it back to the device it came from.
     */
    class CopyReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val text = intent.getStringExtra(EXTRA_NOTE) ?: return
            if (PhoneClipboard.write(context, text)) {
                runCatching { Toast.makeText(context, R.string.clipboard_history_copied, Toast.LENGTH_SHORT).show() }
            }
        }
    }

    private fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_chat), NotificationManager.IMPORTANCE_DEFAULT),
        )
    }

    private fun openChat(context: Context, deviceId: String): PendingIntent = PendingIntent.getActivity(
        context,
        deviceId.hashCode(),
        Intent(context, MainActivity::class.java)
            .setData(questionUri("chat", deviceId))
            .putExtra(EXTRA_OPEN_CHAT, deviceId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
}
