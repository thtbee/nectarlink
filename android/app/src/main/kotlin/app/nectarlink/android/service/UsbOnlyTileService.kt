// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.mirror.PcInput
import app.nectarlink.android.ui.Preferences

/** The "USB only" Quick Settings tile: on, PCs are reached only through a cable. */
class UsbOnlyTileService : TileService() {
    private val appearance by lazy { getSharedPreferences("appearance", Context.MODE_PRIVATE) }
    private val listener = SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
        if (key == Preferences.USB_ONLY || key == null) render(Preferences.isUsbOnlyEnabled(this))
    }

    override fun onStartListening() {
        super.onStartListening()
        appearance.registerOnSharedPreferenceChangeListener(listener)
        render(Preferences.isUsbOnlyEnabled(this))
    }

    override fun onStopListening() {
        appearance.unregisterOnSharedPreferenceChangeListener(listener)
        super.onStopListening()
    }

    override fun onClick() {
        super.onClick()
        // Only for whoever holds the phone, as NectarLink's screens are.
        if (PcInput.answeredByPc(this)) return
        // It cuts the phone off from PCs that aren't on a cable.
        if (isLocked) unlockAndRun(::switch) else switch()
    }

    private fun switch() {
        val app = application as NectarlinkApplication
        app.resumeAfterAndroidStop()
        app.core.setUsbOnly(!Preferences.isUsbOnlyEnabled(this))
    }

    private fun render(usbOnly: Boolean) {
        val tile = qsTile ?: return
        tile.state = if (usbOnly) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = getString(if (usbOnly) R.string.power_tile_on else R.string.power_tile_off)
        }
        tile.updateTile()
    }
}
