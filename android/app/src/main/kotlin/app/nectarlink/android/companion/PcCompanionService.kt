// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.companion

import android.companion.AssociationInfo
import android.companion.CompanionDeviceService
import android.companion.DevicePresenceEvent
import android.os.Build
import androidx.annotation.RequiresApi
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.service.ConnectionService

/**
 * Bound by Android's CompanionDeviceManager when an associated PC's
 * Bluetooth beacon appears nearby (see [PcCompanion]).
 * Wakes the foreground [ConnectionService] and triggers an immediate LAN/BLE
 * reconnect in [app.nectarlink.android.core.Core].
 */
@RequiresApi(Build.VERSION_CODES.S)
class PcCompanionService : CompanionDeviceService() {

    @Deprecated("Deprecated in API 36 in favor of onDevicePresenceEvent")
    @Suppress("DEPRECATION")
    override fun onDeviceAppeared(associationInfo: AssociationInfo) {
        super.onDeviceAppeared(associationInfo)
        wakeAndReconnect()
    }

    // On Android 12 (API 31 and 32) these two are abstract: calling super, or
    // leaving one out, crashes with AbstractMethodError when Android calls it.
    @Deprecated("Deprecated in API 33")
    @Suppress("DEPRECATION")
    override fun onDeviceAppeared(address: String) {
        wakeAndReconnect()
    }

    @Deprecated("Deprecated in API 33")
    @Suppress("DEPRECATION")
    override fun onDeviceDisappeared(address: String) {
        // Nothing to do: the connection notices a PC that's gone on its own.
    }

    @RequiresApi(Build.VERSION_CODES.BAKLAVA)
    override fun onDevicePresenceEvent(event: DevicePresenceEvent) {
        super.onDevicePresenceEvent(event)
        if (event.event == DevicePresenceEvent.EVENT_BLE_APPEARED ||
            event.event == DevicePresenceEvent.EVENT_BT_CONNECTED
        ) {
            wakeAndReconnect()
        }
    }

    private fun wakeAndReconnect() {
        val appContext = applicationContext ?: return
        if (!app.nectarlink.android.ui.Preferences.canReconnectInBackground(appContext)) {
            return
        }
        val core = (appContext as? NectarlinkApplication)?.core
        val state = core?.state?.value
        if (state != null && state.status is app.nectarlink.android.core.CoreStatus.Ready && state.devices.isEmpty()) {
            PcCompanion.disassociateForRemovedPc(appContext, pcName = null, noDevicesRemaining = true)
            return
        }
        ConnectionService.start(appContext, allowForegroundFallback = true)
        core?.reconnectNow()
    }
}
