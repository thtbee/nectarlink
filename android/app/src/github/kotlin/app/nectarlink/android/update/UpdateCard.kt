// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.update

import android.content.Intent
import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.ui.settings.ActionRow
import app.nectarlink.android.ui.settings.BlockRow
import app.nectarlink.android.ui.settings.SegmentRow
import app.nectarlink.android.ui.settings.SettingRow
import app.nectarlink.android.ui.settings.SettingsCardScope
import app.nectarlink.android.ui.settings.SettingsGroup
import app.nectarlink.android.ui.settings.SwitchRow
import app.nectarlink.android.ui.theme.LocalReducedMotion

/** The update a state is about, if any. */
private val AppUpdater.State.update: AppUpdater.Update?
    get() = when (this) {
        is AppUpdater.State.Available -> update
        is AppUpdater.State.NeedsPermission -> update
        is AppUpdater.State.Downloading -> update
        is AppUpdater.State.Installing -> update
        is AppUpdater.State.Failed -> update
        else -> null
    }

/** Whether [UpdateCard] has anything to show. */
@Composable
fun hasUpdateCard(updater: AppUpdater): Boolean {
    val state by updater.state.collectAsStateWithLifecycle()
    return state.update != null
}

/** "NectarLink 0.2.0 is available" on Home, while there's an update to talk about. */
@Composable
fun UpdateCard(updater: AppUpdater, modifier: Modifier = Modifier) {
    val state by updater.state.collectAsStateWithLifecycle()
    val update = state.update ?: return
    UpdatePanel(updater, state, update, modifier)
}

/** One update's status, progress and actions, for the Home card and Settings. */
@Composable
private fun UpdatePanel(updater: AppUpdater, state: AppUpdater.State, update: AppUpdater.Update, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val failure = (state as? AppUpdater.State.Failed)?.reason
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        modifier = modifier,
    ) {
        Column(Modifier.fillMaxWidth().padding(20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(stringResource(R.string.update_title, update.title(context)), style = MaterialTheme.typography.titleMedium)
            val status = when {
                state is AppUpdater.State.Downloading && state.waitingForNetwork -> stringResource(R.string.update_waiting_network)
                state is AppUpdater.State.Downloading && state.total > 0 -> stringResource(
                    R.string.update_downloading_progress,
                    Formatter.formatShortFileSize(context, state.done),
                    Formatter.formatShortFileSize(context, state.total),
                )
                state is AppUpdater.State.Downloading -> stringResource(R.string.update_downloading)
                state is AppUpdater.State.Installing -> stringResource(R.string.update_installing)
                state is AppUpdater.State.NeedsPermission -> stringResource(R.string.update_not_allowed)
                failure == AppUpdater.Reason.Damaged -> stringResource(R.string.update_damaged)
                failure == AppUpdater.Reason.Install -> stringResource(R.string.update_install_failed)
                failure == AppUpdater.Reason.Unverified -> stringResource(R.string.update_unverified)
                failure == AppUpdater.Reason.Withdrawn -> stringResource(R.string.update_withdrawn)
                failure != null -> stringResource(R.string.update_offline)
                else -> stringResource(R.string.update_text)
            }
            Text(status, style = MaterialTheme.typography.bodyMedium)
            when {
                state is AppUpdater.State.Downloading && state.total > 0 && !state.waitingForNetwork -> LinearProgressIndicator(
                    progress = { (state.done.toFloat() / state.total).coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth(),
                )
                state is AppUpdater.State.Downloading || state is AppUpdater.State.Installing ->
                    if (LocalReducedMotion.current) {
                        LinearProgressIndicator(progress = { 0.5f }, modifier = Modifier.fillMaxWidth())
                    } else {
                        LinearProgressIndicator(Modifier.fillMaxWidth())
                    }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                when (state) {
                    is AppUpdater.State.NeedsPermission -> Button(onClick = { context.startActivity(updater.allowInstallsIntent()) }) {
                        Text(stringResource(R.string.action_allow))
                    }
                    is AppUpdater.State.Available, is AppUpdater.State.Failed -> if (failure == AppUpdater.Reason.Withdrawn) {
                        Button(onClick = updater::checkNow) { Text(stringResource(R.string.update_check)) }
                    } else {
                        Button(onClick = { updater.requestInstall(update)?.let(context::startActivity) }) {
                            Text(stringResource(if (failure != null) R.string.action_try_again else R.string.action_update))
                        }
                    }
                    else -> Unit
                }
                TextButton(onClick = {
                    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, update.notesUrl.toUri())) }
                }) {
                    Text(stringResource(R.string.update_whats_new))
                }
            }
        }
    }
}

/**
 * The update check in Settings › Help and about › About: Check, and what the last check
 * found, or the update itself with its progress and buttons.
 */
@Composable
internal fun SettingsCardScope.UpdateCheckRow(updater: AppUpdater) {
    if (!updater.enabled) return
    val state by updater.state.collectAsStateWithLifecycle()
    val update = state.update
    if (update != null) {
        BlockRow(SettingRow.UPDATE_CHECK.key) { UpdatePanel(updater, state, update, Modifier.fillMaxWidth()) }
        return
    }
    val result = when (val shown = state) {
        AppUpdater.State.Checking -> stringResource(R.string.update_checking)
        AppUpdater.State.UpToDate -> stringResource(R.string.update_up_to_date_version, BuildConfig.VERSION_NAME)
        is AppUpdater.State.Failed -> stringResource(
            if (shown.reason == AppUpdater.Reason.Unverified) R.string.update_unverified else R.string.update_check_failed,
        )
        else -> stringResource(R.string.update_current_version, BuildConfig.VERSION_NAME)
    }
    ActionRow(
        key = SettingRow.UPDATE_CHECK.key,
        title = stringResource(R.string.update_check),
        hint = result,
        button = if (state is AppUpdater.State.Checking) null else stringResource(R.string.update_check),
        outlined = true,
        onClick = updater::checkNow,
    )
    if (state is AppUpdater.State.Checking) {
        BlockRow("help.checking") {
            if (LocalReducedMotion.current) {
                LinearProgressIndicator(progress = { 0.5f }, modifier = Modifier.fillMaxWidth())
            } else {
                LinearProgressIndicator(Modifier.fillMaxWidth())
            }
        }
    }
}

/**
 * Settings › Help and about › Updates: automatic checks and installs, and the channel.
 * Installing by itself needs automatic checks, as on the PC.
 */
@Composable
internal fun UpdateRows(updater: AppUpdater, label: String) {
    if (!updater.enabled) return
    val autoCheck by updater.autoCheck.collectAsStateWithLifecycle()
    val auto by updater.autoInstall.collectAsStateWithLifecycle()
    val channel by updater.channel.collectAsStateWithLifecycle()
    SettingsGroup(label) {
        SwitchRow(
            key = SettingRow.UPDATE_AUTO_CHECK.key,
            title = stringResource(R.string.update_check_auto_title),
            hint = stringResource(R.string.update_check_auto_text),
            checked = autoCheck,
            onCheckedChange = updater::setAutoCheck,
        )
        SwitchRow(
            key = SettingRow.UPDATE_AUTO_INSTALL.key,
            title = stringResource(R.string.update_auto_title),
            hint = stringResource(R.string.update_auto_text),
            checked = auto && autoCheck,
            enabled = autoCheck,
            onCheckedChange = updater::setAutoInstall,
        )
        SegmentRow(
            key = SettingRow.UPDATE_CHANNEL.key,
            title = stringResource(R.string.update_channel_title),
            hint = stringResource(
                if (channel == AppUpdater.Channel.Nightly) R.string.update_channel_nightly_text else R.string.update_channel_stable_text,
            ),
            options = listOf(
                AppUpdater.Channel.Stable.key to stringResource(R.string.update_channel_stable),
                AppUpdater.Channel.Nightly.key to stringResource(R.string.update_channel_nightly),
            ),
            selected = channel.key,
            onSelect = { key -> AppUpdater.Channel.parse(key)?.let(updater::setChannel) },
        )
    }
}
