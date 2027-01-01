// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File

/**
 * Brings the connection back after the phone restarts or NectarLink is
 * updated, without waiting for the app to be opened. Starting the core starts
 * the connection service when a PC is paired (Core.start). After an update,
 * the new version also says so in a notification.
 */
class StartupReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val updated = when (intent.action) {
            Intent.ACTION_MY_PACKAGE_REPLACED -> true
            Intent.ACTION_BOOT_COMPLETED -> false
            else -> return
        }
        if (Preferences.isAppQuit(context)) {
            // Stays off, and says nothing, but the update's download goes.
            if (updated) runCatching { File(context.cacheDir, "updates").deleteRecursively() }
            return
        }
        val app = context.applicationContext as NectarlinkApplication
        // With USB only, the PC starts it when it finds the phone on the cable.
        if (!Preferences.canReconnectInBackground(context)) {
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
                if (wantsConnection(app.core.state.value)) {
                    ConnectionService.start(context, fromForeground = false, allowForegroundFallback = true)
                }
                if (updated) app.updater.onUpdated()
            } finally {
                pending.finish()
            }
        }
    }

    internal companion object {
        private const val START_WAIT_MS = 8_000L

        /**
         * Whether to start the connection service: with a PC paired, and also while the core still
         * starts. The first start after an update can take long (it upgrades the database), and once
         * the broadcast is over Android may not let the service start. It ends itself when no
         * PC turns out to be paired.
         */
        internal fun wantsConnection(state: CoreState): Boolean =
            state.devices.isNotEmpty() || state.status is CoreStatus.Starting
    }
}
