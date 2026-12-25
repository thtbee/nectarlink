// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.os.Build
import android.service.quicksettings.TileService
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * The "Send clipboard" Quick Settings tile. While the shade shows it, it reads
 * who gets it under its name, or "Not connected" when no PC is (tapping still queues the clip
 * for when one is back). Long-pressing it opens the app (`QS_TILE_PREFERENCES`).
 */
class ClipboardTileService : TileService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var watching: Job? = null

    override fun onStartListening() {
        super.onStartListening()
        watching?.cancel()
        // Only a core that's already running: opening the shade mustn't start one.
        val core = (application as? NectarlinkApplication)?.coreIfInitialized()
        if (core == null) {
            show(emptyList())
            return
        }
        watching = scope.launch {
            core.state.map { state -> state.devices.filter { it.online }.map { it.name } }
                .distinctUntilChanged()
                .collect { show(it) }
        }
    }

    override fun onStopListening() {
        watching?.cancel()
        watching = null
        super.onStopListening()
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    @SuppressLint("StartActivityAndCollapseDeprecated") // The Intent overload is the only one before Android 14.
    override fun onClick() {
        super.onClick()
        val intent = SendActivity.sendClipboardIntent(this)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(
                PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT),
            )
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }

    /** The tile keeps its look; only the line under its name changes (Android 10+). */
    private fun show(connected: List<String>) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        val tile = qsTile ?: return
        val subtitle = if (connected.isEmpty()) getString(R.string.not_connected) else getString(R.string.transfer_to, connected.joinToString(", "))
        if (tile.subtitle?.toString() == subtitle) return
        tile.subtitle = subtitle
        tile.updateTile()
    }
}
