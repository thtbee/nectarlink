// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.clipboard

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.util.Log
import app.nectarlink.android.NectarlinkApplication
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** The "Send clipboard" Quick Settings tile. */
class ClipboardTileService : TileService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var observeJob: Job? = null

    override fun onStartListening() {
        super.onStartListening()
        observeJob?.cancel()
        val core = (application as? NectarlinkApplication)?.core ?: return updateTile(false)
        observeJob = scope.launch {
            core.state.collect { state ->
                updateTile(state.devices.any { it.online })
            }
        }
    }

    override fun onStopListening() {
        observeJob?.cancel()
        observeJob = null
        super.onStopListening()
    }

    override fun onDestroy() {
        observeJob?.cancel()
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

    private fun updateTile(connected: Boolean) {
        val tile = qsTile ?: return
        val newState = if (connected) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (tile.state == newState) return
        tile.state = newState
        tile.updateTile()
    }

    companion object {
        fun request(context: Context) {
            runCatching {
                TileService.requestListeningState(context, ComponentName(context, ClipboardTileService::class.java))
            }.onFailure { Log.d(TAG, "can't refresh the clipboard tile", it) }
        }

        private const val TAG = "ClipboardTile"
    }
}
