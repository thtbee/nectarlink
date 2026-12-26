// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.Manifest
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
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Where the user types wireless debugging's pairing code: Android closes
 * its pairing dialog when another app comes to the front, so the code is
 * typed into this notification's reply field instead, with the dialog
 * still open behind it. Where the reply field doesn't show or comes back
 * empty (MIUI 13, #669), Type the code opens [PairingCodeActivity] beside
 * Settings.
 */
object PairingNotification {
    /** Set up to come through Do Not Disturb (#496); channels can't change that later. */
    private const val CHANNEL = "elevated_pairing"
    /** The first channel, without that. */
    private const val OLD_CHANNEL = "elevated"
    private const val ID = 7
    private const val GROUP = "app.nectarlink.elevated_pairing"
    private const val KEY_CODE = "code"
    /** How long the receiver waits for pairing before letting Android move on. */
    private const val RECEIVER_MS = 8_000L
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /**
     * Asks for the code; false if notifications are off for the app. [collapsed]
     * is all a collapsed notification shows, and many phones keep it collapsed,
     * which hides the Enter code button: by default it says how to get to it.
     * [dndHint] is for the user's own request; status updates leave it off,
     * so one attempt explains Do Not Disturb once.
     */
    fun show(
        context: Context,
        text: String = context.getString(R.string.elevated_pair_text),
        collapsed: String = context.getString(R.string.elevated_pair_collapsed),
        dndHint: Boolean = true,
    ): Boolean {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            return false
        }
        val manager = context.getSystemService(NotificationManager::class.java) ?: return false
        manager.deleteNotificationChannel(OLD_CHANNEL)
        // The user asked for the code just now, so it may pass Do Not Disturb.
        // Android only honours that with DND access and a mode that lets
        // priority channels through, so say why the code may not show (#496).
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_elevated), NotificationManager.IMPORTANCE_HIGH)
                .apply { setBypassDnd(true) },
        )
        if (showsDndHint(dndHint, manager.currentInterruptionFilter)) {
            // Pairing updates run on an IO thread, and a Toast made off a
            // Looper thread crashes the app on Android 11 and later (#899).
            ContextCompat.getMainExecutor(context).execute {
                Toast.makeText(context, R.string.elevated_pair_dnd, Toast.LENGTH_LONG).show()
            }
        }
        val reply = PendingIntent.getBroadcast(
            context, ID, Intent(context, Receiver::class.java),
            PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val action = NotificationCompat.Action.Builder(0, context.getString(R.string.elevated_pair_action), reply)
            .addRemoteInput(RemoteInput.Builder(KEY_CODE).setLabel(context.getString(R.string.elevated_pair_hint)).build())
            .build()
        // An activity straight from the notification: Android 12 doesn't let
        // the receiver above open one.
        val type = NotificationCompat.Action.Builder(
            0, context.getString(R.string.elevated_pair_type), PairingCodeActivity.pendingIntent(context, ID),
        ).build()
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.elevated_pair_title))
            .setContentText(collapsed)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .addAction(action)
            .addAction(type)
            // A group of its own: left ungrouped, Android and ColorOS fold it in
            // with NectarLink's other notifications, where Enter code can't be
            // reached (#1502).
            .setGroup(GROUP)
            .setOnlyAlertOnce(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .build()
        return runCatching { NotificationManagerCompat.from(context).notify(ID, notification) }.isSuccess
    }

    /** Whether to say why the code may not come through: asked for, and a mode that holds some notifications back. */
    internal fun showsDndHint(dndHint: Boolean, interruptionFilter: Int): Boolean =
        dndHint &&
            interruptionFilter != NotificationManager.INTERRUPTION_FILTER_ALL &&
            interruptionFilter != NotificationManager.INTERRUPTION_FILTER_UNKNOWN

    fun dismiss(context: Context) = NotificationManagerCompat.from(context).cancel(ID)

    /** Why the last pairing failed, as a message. */
    internal fun failure(): Int = when ((Elevated.state.value as? Elevated.State.Failed)?.reason) {
        Elevated.Reason.NoPairingDialog -> R.string.elevated_no_dialog
        Elevated.Reason.WrongCode -> R.string.elevated_wrong_code
        else -> R.string.elevated_failed
    }

    /**
     * Pairs with [code] on the app's own scope, so it carries on when what
     * asked for it goes away, keeping the notification up to date; [onDone]
     * gets null once paired, or why it wasn't.
     */
    internal fun pair(context: Context, code: String, onDone: (Int?) -> Unit = {}) {
        val app = context.applicationContext
        val pairing = app.getString(R.string.elevated_pairing)
        show(app, pairing, collapsed = pairing, dndHint = false)
        scope.launch {
            val why = if (Elevated.pair(code)) null else failure()
            if (why == null) {
                dismiss(app)
            } else {
                val message = app.getString(why)
                show(app, message, collapsed = message, dndHint = false)
            }
            onDone(why)
        }
    }

    /** The code the user typed. */
    class Receiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val typed = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(KEY_CODE)
            val app = context.applicationContext
            // No reply at all: the field didn't show or gave nothing back (#669).
            if (typed.isNullOrBlank()) {
                val message = app.getString(R.string.elevated_pair_no_reply)
                show(app, message, collapsed = message, dndHint = false)
                return
            }
            val code = PairingCode.parse(typed)
            if (code == null) {
                val message = app.getString(R.string.elevated_wrong_code)
                show(app, message, collapsed = message, dndHint = false)
                return
            }
            val pending = goAsync()
            // Android stops a receiver after about ten seconds (an "isn't
            // responding" error), and finding the pairing dialog alone can take
            // that long: let it go in time; the pairing carries on.
            val released = AtomicBoolean(false)
            val release = { if (released.compareAndSet(false, true)) pending.finish() }
            scope.launch {
                delay(RECEIVER_MS)
                release()
            }
            pair(app, code) { release() }
        }
    }
}
