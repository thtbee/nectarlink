// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Intent
import android.content.SharedPreferences
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.annotation.StringRes
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.mirror.PcInput
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * The "NectarLink" Quick Settings tile: on while NectarLink runs. Tapping it when on
 * does what Quit does in the app (the service, the core and every connection stop), with
 * the phone locked once it's unlocked; tapping it when off starts NectarLink again, the same as opening the app after Quit.
 * Long-pressing it opens the app (`QS_TILE_PREFERENCES` on [MainActivity]).
 */
class PowerTileService : TileService() {
    private val app get() = application as NectarlinkApplication
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var watching: Job? = null
    private var quitWatch: SharedPreferences.OnSharedPreferenceChangeListener? = null

    /** Whether NectarLink runs, as [PowerTile.isOn] has it. */
    private var on = false

    /** Whether a PC is connected, as the running core last said. */
    private var online = false

    override fun onStartListening() {
        super.onStartListening()
        quitWatch = Preferences.watchAppQuit(this) { follow() }
        follow()
    }

    override fun onStopListening() {
        watching?.cancel()
        watching = null
        quitWatch?.let { Preferences.stopWatchingAppQuit(this, it) }
        quitWatch = null
        super.onStopListening()
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    /** Shows the state now, and follows a running core's connections while the shade is open. */
    private fun follow() {
        watching?.cancel()
        watching = null
        online = false
        on = isOn()
        render()
        if (Preferences.isAppQuit(this)) return
        // Only a core that's already there: opening the shade mustn't start one.
        val core = app.coreIfInitialized() ?: return
        watching = scope.launch {
            core.state.map { state -> state.status to state.devices.any { it.online } }
                .distinctUntilChanged()
                .collect { (_, connected) ->
                    online = connected
                    on = isOn()
                    render()
                }
        }
    }

    private fun isOn(): Boolean = PowerTile.isOn(
        quit = Preferences.isAppQuit(this),
        core = app.coreIfInitialized()?.state?.value?.status,
        startsItself = Preferences.canReconnectInBackground(this),
    )

    override fun onClick() {
        super.onClick()
        // NectarLink's own switches are for whoever holds the phone, as its screens are.
        if (PcInput.answeredByPc(this)) return
        when (PowerTile.tap(on = isOn())) {
            PowerTile.Tap.QUIT -> whenUnlocked { app.quitApp() }
            PowerTile.Tap.START -> start()
        }
        follow()
    }

    /** Quitting cuts the phone off from its PCs, Ring and Lock too: on the lock screen it asks to unlock first. */
    private fun whenUnlocked(action: () -> Unit) {
        if (!isLocked) return action()
        unlockAndRun {
            action()
            follow()
        }
    }

    /**
     * Starts NectarLink again from the tile. The connection service starts here, while
     * Android lets a tile that was just tapped start one; where it can't run (background
     * service off in Settings, USB only with no cable, or Android refused it), the app opens
     * instead, which is how NectarLink runs then.
     */
    private fun start() {
        app.resumeAfterQuit()
        // Off without having been quit: it ran only while it was open, or couldn't start.
        app.core.start()
        if (!ConnectionService.start(this, fromForeground = false, allowForegroundFallback = true)) openApp()
    }

    @SuppressLint("StartActivityAndCollapseDeprecated") // The Intent overload is the only one before Android 14.
    private fun openApp() {
        val intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(
                PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT),
            )
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }

    private fun render() {
        val tile = qsTile ?: return
        val look = PowerTile.look(on = on, online = online)
        tile.state = if (look.active) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) tile.subtitle = getString(look.subtitle)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) tile.stateDescription = getString(look.state)
        tile.updateTile()
    }
}

/** What the NectarLink tile shows and does, apart from Android (unit-tested). */
internal object PowerTile {
    /** What a tap does. */
    enum class Tap {
        /** Stops NectarLink, as Quit does. */
        QUIT,

        /** Starts it again, as opening the app after Quit does. */
        START,
    }

    /** How the tile looks: on or off, the line under its name, and what a screen reader says. */
    data class Look(val active: Boolean, @StringRes val subtitle: Int, @StringRes val state: Int)

    /**
     * Whether NectarLink runs: its [core] is up, or on its way up because the settings keep it
     * running ([startsItself]). With Run in the background off or USB only on, the core stops
     * once the app is closed or the cable is out, though nobody quit it.
     */
    fun isOn(quit: Boolean, core: CoreStatus?, startsItself: Boolean): Boolean = when {
        quit || core is CoreStatus.Failed -> false
        core is CoreStatus.Ready -> true
        else -> startsItself
    }

    fun tap(on: Boolean): Tap = if (on) Tap.QUIT else Tap.START

    fun look(on: Boolean, online: Boolean): Look = when {
        !on -> Look(active = false, subtitle = R.string.power_tile_off, state = R.string.power_tile_state_off)
        online -> Look(active = true, subtitle = R.string.power_tile_connected, state = R.string.power_tile_state_on)
        else -> Look(active = true, subtitle = R.string.power_tile_on, state = R.string.power_tile_state_on)
    }
}
