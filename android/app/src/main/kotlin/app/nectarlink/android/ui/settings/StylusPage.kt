// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.ui.remote.PcPenPrefs
import app.nectarlink.android.ui.remote.PressureFeel
import app.nectarlink.android.ui.remote.StylusSideButton
import app.nectarlink.android.ui.remote.hasAirCommand

/**
 * Settings › Screen and control › Stylus (#1247), on a phone or tablet that has (or once
 * had) a stylus: whether it's the PC's pen, what its side button does, and how hard it
 * presses. The side button and pressure grey out while the stylus is a finger.
 */
@Composable
internal fun StylusPage() {
    val context = LocalContext.current
    val prefs by remember(context) { PcPenPrefs.prefs(context) }.collectAsStateWithLifecycle()
    val airCommand = remember(context) { hasAirCommand(context) }
    SettingsGroup(null) {
        SwitchRow(
            key = SettingRow.STYLUS_PEN.key,
            title = stringResource(R.string.settings_stylus_use_as_pen),
            hint = stringResource(R.string.settings_stylus_use_as_pen_hint),
            checked = prefs.useAsPen,
            onCheckedChange = { PcPenPrefs.setUseAsPen(context, it) },
        )
        SegmentRow(
            key = SettingRow.STYLUS_BUTTON.key,
            title = stringResource(R.string.settings_stylus_side_button),
            // Samsung's Air command takes the button first unless it's turned off there.
            hint = if (airCommand) stringResource(R.string.settings_stylus_air_command) else null,
            options = listOf(
                StylusSideButton.Pen.name to stringResource(R.string.settings_stylus_side_button_pen),
                StylusSideButton.Eraser.name to stringResource(R.string.settings_stylus_side_button_eraser),
            ),
            selected = prefs.sideButton.name,
            enabled = prefs.useAsPen,
            onSelect = { picked -> PcPenPrefs.setSideButton(context, StylusSideButton.valueOf(picked)) },
        )
        SegmentRow(
            key = SettingRow.STYLUS_PRESSURE.key,
            title = stringResource(R.string.settings_stylus_pressure_feel),
            options = listOf(
                PressureFeel.Soft.name to stringResource(R.string.settings_stylus_pressure_soft),
                PressureFeel.Normal.name to stringResource(R.string.settings_stylus_pressure_normal),
                PressureFeel.Firm.name to stringResource(R.string.settings_stylus_pressure_firm),
            ),
            selected = prefs.pressureFeel.name,
            enabled = prefs.useAsPen,
            onSelect = { picked -> PcPenPrefs.setPressureFeel(context, PressureFeel.valueOf(picked)) },
        )
    }
}
