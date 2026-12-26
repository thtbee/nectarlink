// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.update

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import app.nectarlink.android.ui.settings.SettingsCardScope

/** Never: the store this build came from updates it. */
@Composable
@Suppress("UNUSED_PARAMETER")
fun hasUpdateCard(updater: AppUpdater): Boolean = false

/** Nothing to show: the store this build came from updates it. */
@Composable
@Suppress("UNUSED_PARAMETER")
fun UpdateCard(updater: AppUpdater, modifier: Modifier = Modifier) = Unit

/** Nothing to check: the store this build came from updates it. */
@Composable
@Suppress("UNUSED_PARAMETER", "UnusedReceiverParameter")
internal fun SettingsCardScope.UpdateCheckRow(updater: AppUpdater) = Unit

/** No update settings: the store this build came from updates it. */
@Composable
@Suppress("UNUSED_PARAMETER")
internal fun UpdateRows(updater: AppUpdater, label: String) = Unit
