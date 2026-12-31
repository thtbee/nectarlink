// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.util.Log
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Brings the connection back after the phone closed NectarLink, or Android refused to start its
 * service: an alarm about every 15 minutes looks whether it runs. Android restarts a closed
 * service by itself, but some phones don't, and a refused start is never tried again.
 *
 * The alarm doesn't wake the phone: one that sleeps gets it once its screen is on or something
 * else woke it. It's only there while NectarLink may use the battery without limits, as Android
 * lets no other app start such a service from an alarm, and goes with Quit, Run in the background
 * off, USB only and the last PC.
 */
internal object ComeBack {
    /** Whether this process set the alarm. */
    @Volatile internal var setHere = false

    /**
     * Sets the alarm, or takes it away where it has no place. One that this process set stays as it
     * is. One from before is set anew: after Force stop its [PendingIntent] can still be there
     * without it.
     */
    @Synchronized
    fun sync(context: Context) {
        if (!wanted(Preferences.canReconnectInBackground(context), BackgroundAccess.isUnrestricted(context))) return cancel(context)
        if (setHere && pending(context, PendingIntent.FLAG_NO_CREATE) != null) return
        val alarm = pending(context, PendingIntent.FLAG_UPDATE_CURRENT) ?: return
        runCatching {
            context.getSystemService(AlarmManager::class.java)?.setInexactRepeating(
                AlarmManager.ELAPSED_REALTIME,
                SystemClock.elapsedRealtime() + AlarmManager.INTERVAL_FIFTEEN_MINUTES,
                AlarmManager.INTERVAL_FIFTEEN_MINUTES,
                alarm,
            )
            setHere = true
        }.onFailure {
            alarm.cancel()
            Log.w(TAG, "can't set the alarm that brings the connection back", it)
        }
    }

    @Synchronized
    fun cancel(context: Context) {
        setHere = false
        val alarm = pending(context, PendingIntent.FLAG_NO_CREATE) ?: return
        runCatching { context.getSystemService(AlarmManager::class.java)?.cancel(alarm) }
        alarm.cancel()
    }

    internal fun wanted(mayRun: Boolean, unrestricted: Boolean): Boolean = mayRun && unrestricted

    private fun pending(context: Context, flag: Int): PendingIntent? = PendingIntent.getBroadcast(
        context,
        0,
        Intent(context, ComeBackReceiver::class.java),
        flag or PendingIntent.FLAG_IMMUTABLE,
    )

    internal const val TAG = "ComeBack"
}

/** [ComeBack]'s alarm. */
class ComeBackReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        // Set to stay off since, or limited again: the next start sets the alarm anew.
        ComeBack.sync(context)
        if (!ComeBack.wanted(Preferences.canReconnectInBackground(context), BackgroundAccess.isUnrestricted(context))) return
        if (ConnectionService.runningInForeground) return
        val app = context.applicationContext as? NectarlinkApplication ?: return
        val pending = goAsync()
        CoroutineScope(Dispatchers.Default).launch {
            try {
                app.core.start()
                withTimeoutOrNull(START_WAIT_MS) { app.core.state.first { it.status !is CoreStatus.Starting } }
                if (!StartupReceiver.wantsConnection(app.core.state.value)) {
                    ComeBack.cancel(app)
                } else if (!ConnectionService.runningInForeground) {
                    val started = ConnectionService.start(app, fromForeground = false, allowForegroundFallback = true)
                    Log.i(ComeBack.TAG, "the connection wasn't up; started it again: $started")
                }
            } finally {
                pending.finish()
            }
        }
    }

    private companion object {
        const val START_WAIT_MS = 8_000L
    }
}
