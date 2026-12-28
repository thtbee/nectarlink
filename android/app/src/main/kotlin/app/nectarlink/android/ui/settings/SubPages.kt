// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.proximity.PROXIMITY_OFF

/**
 * The heavier flows, each a page of its own rather than a dialog or a long block inside
 * a card: Pause for banking apps, battery limit alerts, relay servers, where received
 * files show, and a PC's away limits.
 */
@Composable
internal fun SubPage(
    page: SettingsPage.Sub,
    env: SettingsEnv,
    onBack: (() -> Unit)?,
    highlight: SettingsHighlight?,
    onHighlightShown: (SettingsHighlight) -> Unit,
) {
    val device = page.deviceId?.let { env.state.device(it) }
    if (page.deviceId != null && device == null) return
    SettingsPageFrame(
        page = page,
        title = stringResource(page.sub.title),
        onBack = onBack,
        highlight = highlight,
        onHighlightShown = onHighlightShown,
        bottomPadding = env.bottomPadding,
    ) {
        when (page.sub) {
            SettingsSub.BANKING -> if (BuildConfig.BANKING_PAUSE) {
                SettingsGroup(null) {
                    // Its own file keeps its insides, so work on it merges cleanly (#1236).
                    BlockRow(SettingRow.BANKING_CHOOSE.key) { BankingPauseAccess(hideElevated = env.state.hideElevated) }
                }
            }
            SettingsSub.BATTERY_LIMITS -> SettingsGroup(null) {
                BlockRow("lim.all") { BatteryLimitsSetting() }
            }
            SettingsSub.RELAY -> RelaySettingsPage(env.state.awayMode)
            SettingsSub.RECEIVED_FOLDER -> ReceivedFolderPage()
            SettingsSub.STYLUS -> StylusPage()
            // A long list, so it scrolls by itself: SettingsPageContent shows LicensesPage.
            SettingsSub.LICENSES -> Unit
            SettingsSub.WIFI -> if (device != null) WifiSharePage(device)
            SettingsSub.AWAY -> if (device != null) {
                PageNote(stringResource(R.string.settings_away_intro, device.name), Modifier.padding(top = 2.dp))
                SettingsGroup(null) {
                    BlockRow("away.all") {
                        ProximitySection(
                            device = device,
                            settings = env.state.proximitySettings[device.id] ?: PROXIMITY_OFF,
                            view = env.state.proximity[device.id],
                        )
                    }
                }
            }
        }
    }
}
