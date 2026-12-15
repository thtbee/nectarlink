// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Brings the connection back after the phone restarts or NectarLink is
 * updated, without waiting for the app to be opened. Starting the core starts
 * the connection service when a PC is paired (Core.start). After an update,
 * the new version also says so in a notification.
 */
class StartupReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (Preferences.isAppQuit(context)) return
        val updated = when (intent.action) {
            Intent.ACTION_MY_PACKAGE_REPLACED -> true
            Intent.ACTION_BOOT_COMPLETED -> false
            else -> return
        }
        val app = context.applicationContext as NectarlinkApplication
        if (!Preferences.isBackgroundServiceEnabled(context)) {
            if (updated) app.updater.onUpdated()
            return
        }
        val pending = goAsync()
        CoroutineScope(Dispatchers.Default).launch {
            try {
                app.core.start()
                // Kept alive until the core is up, so the service starts inside the
                // window Android allows after these broadcasts.
                withTimeoutOrNull(START_WAIT_MS) { app.core.state.first { it.status !is CoreStatus.Starting } }
                if (app.core.state.value.devices.isNotEmpty()) {
                    ConnectionService.start(context, fromForeground = false, allowForegroundFallback = true)
                }
                if (updated) app.updater.onUpdated()
            } finally {
                pending.finish()
            }
        }
    }

    private companion object {
        const val START_WAIT_MS = 8_000L
    }
}
