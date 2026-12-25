// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.ui.Preferences
import app.nectarlink.core.countHealth
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * A PC plugged in over USB starts the app here, through adb, when nothing answers on
 * the tunnel's port. With USB only on, the app stops while no PC is on the cable and
 * this brings it back. It starts the core, whose listener the PC then reaches; the
 * foreground service, which Android may not let a broadcast start, is the PC's next
 * request (usb.rs).
 *
 * The receiver asks for DUMP, which keeps ordinary apps out, but a user can grant DUMP
 * to any app that asks for it, so nothing here decides pairing. A nonce extra from an
 * older PC is ignored: PCs now hand the core a nonce through
 * [app.nectarlink.android.usb.AdbProbeProvider], which only the shell can ask.
 */
class UsbWakeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val isUsbWake = intent.action == ConnectionService.ACTION_USB_WAKE
        val isWatchdogWake = intent.action == ConnectionService.ACTION_WATCHDOG_WAKE
        if (!isUsbWake && !isWatchdogWake) return
        // Not started for a phone set to run only while it's open.
        val wake = if (isWatchdogWake) {
            Preferences.canReconnectInBackground(context)
        } else {
            Preferences.isUsbOnlyEnabled(context) || Preferences.isBackgroundServiceEnabled(context)
        }
        if (!wake) return
        if (isWatchdogWake) {
            Log.i("Nectarlink", "restarted by Elevated watchdog (broadcast fallback)")
            runCatching { countHealth("watchdog", "ok") }
        }
        val app = context.applicationContext as NectarlinkApplication
        val pending = goAsync()
        CoroutineScope(Dispatchers.Default).launch {
            try {
                app.core.start()
                withTimeoutOrNull(START_WAIT_MS) { app.core.state.first { it.status !is CoreStatus.Starting } }
            } finally {
                pending.finish()
            }
        }
    }

    private companion object {
        const val START_WAIT_MS = 8_000L
    }
}
