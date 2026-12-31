// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.proximity

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.notifications.ownGroup
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * "Allow once?" (#862): a PC asks for something "Mirroring and control only
 * while I'm near" covers while this phone can't tell if it's near. Asked in a
 * notification and on Home; the core's thread waits for the answer. No
 * answer, swiping it away or Not now all refuse.
 */
object ProximityPrompts {
    /** One question waiting for an answer. */
    data class Ask(val id: Int, val pcId: String, val pcName: String, val what: String)

    private const val CHANNEL = "proximity_requests"
    private const val TAG = "proximity_ask"

    /** Inside the core's minute, so the answer still counts. */
    const val WAIT_MS = 58_000L

    private val ids = AtomicInteger(0)
    private val answers = ConcurrentHashMap<Int, CompletableFuture<Boolean>>()
    private val _asks = MutableStateFlow<List<Ask>>(emptyList())

    /** The questions waiting, oldest first, for Home. */
    val asks: StateFlow<List<Ask>> = _asks.asStateFlow()

    /** Asks and waits: true only when the owner allowed it. */
    fun ask(context: Context, pcId: String, pcName: String, what: String, timeoutMs: Long = WAIT_MS): Boolean {
        val text = allowOnceText(what)
        if (text == null) {
            Log.w(TAG, "unknown request: $what")
            return false
        }
        val canNotify = canNotify(context)
        val inFront = ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        // Nowhere to ask: say no now rather than keep the PC waiting a minute.
        if (!canNotify && !inFront) return false
        val ask = Ask(ids.incrementAndGet(), pcId, pcName.ifBlank { context.getString(R.string.your_pc) }, what)
        val answer = CompletableFuture<Boolean>()
        answers[ask.id] = answer
        _asks.update { it + ask }
        try {
            if (canNotify) notify(context, ask, text)
            return runCatching { answer.get(timeoutMs, TimeUnit.MILLISECONDS) }.getOrDefault(false)
        } finally {
            answers.remove(ask.id)
            _asks.update { list -> list.filterNot { it.id == ask.id } }
            runCatching { NotificationManagerCompat.from(context).cancel(TAG, ask.id) }
        }
    }

    /** The owner answered question [id] (on Home or in the notification). */
    fun answer(id: Int, allow: Boolean) {
        answers[id]?.complete(allow)
    }

    private fun canNotify(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
                PackageManager.PERMISSION_GRANTED
        } else {
            NotificationManagerCompat.from(context).areNotificationsEnabled()
        }

    private fun notify(context: Context, ask: Ask, text: Int) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                context.getString(R.string.channel_proximity_requests),
                NotificationManager.IMPORTANCE_HIGH,
            ),
        )
        fun answerIntent(allow: Boolean) = PendingIntent.getBroadcast(
            context,
            ask.id * 2 + if (allow) 1 else 0,
            Intent(context, ProximityAnswerReceiver::class.java)
                .putExtra(ProximityAnswerReceiver.EXTRA_ID, ask.id)
                .putExtra(ProximityAnswerReceiver.EXTRA_ALLOW, allow),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val question = context.getString(text, ask.pcName)
        val decline = answerIntent(false)
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(ask.pcName)
            .setContentText(question)
            .setStyle(NotificationCompat.BigTextStyle().bigText(question))
            .addAction(0, context.getString(R.string.proximity_allow_once), answerIntent(true))
            .addAction(0, context.getString(R.string.action_not_now), decline)
            .setDeleteIntent(decline)
            .setAutoCancel(true)
            .setTimeoutAfter(WAIT_MS)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setGroup(ownGroup(TAG, ask.id.toString()))
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, ask.id, notification) }
    }
}

/** Allow once or Not now in the notification, or the notification swiped away. */
class ProximityAnswerReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getIntExtra(EXTRA_ID, -1)
        if (id < 0) return
        val allow = intent.getBooleanExtra(EXTRA_ALLOW, false)
        if (allow && app.nectarlink.android.mirror.PcInput.answeredByPc(context)) return
        ProximityPrompts.answer(id, allow)
    }

    companion object {
        const val EXTRA_ID = "proximity_ask"
        const val EXTRA_ALLOW = "proximity_allow"
    }
}
