// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.files.ANY_FILE
import app.nectarlink.android.files.pick
import app.nectarlink.android.settings.CopiedSetting
import app.nectarlink.android.settings.CopiedSettings
import app.nectarlink.android.settings.Place
import app.nectarlink.android.settings.SettingsFile
import app.nectarlink.android.settings.SettingsFileOpens
import app.nectarlink.android.settings.SettingsFound
import app.nectarlink.android.ui.remote.pages.ActNames
import app.nectarlink.android.ui.remote.pages.ControlPages
import app.nectarlink.android.ui.remote.pages.PageButton
import app.nectarlink.android.ui.remote.pages.PcAbilities
import app.nectarlink.android.ui.theme.glassModalContainerColor
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * This phone's settings to a file, and another phone's from one (#1709). Both wait for the
 * core, which keeps some of them. A file opened with NectarLink from another app shows here
 * too, as if it had been picked.
 */
@Composable
internal fun SettingsFileGroup(state: CoreState) {
    val context = LocalContext.current
    val ready = state.status is CoreStatus.Ready
    var picked by rememberSaveable { mutableStateOf<String?>(null) }
    val opened by SettingsFileOpens.open.collectAsStateWithLifecycle()
    LaunchedEffect(opened) {
        opened?.let {
            picked = it
            SettingsFileOpens.opened()
        }
    }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(SettingsFile.MIME)) { uri ->
        if (uri != null) (context.applicationContext as NectarlinkApplication).core.exportSettings(uri)
    }
    val open = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) picked = uri.toString()
    }
    SettingsGroup(stringResource(R.string.settings_file_title)) {
        ActionRow(
            key = SettingRow.EXPORT_SETTINGS.key,
            title = stringResource(R.string.settings_export),
            hint = stringResource(R.string.settings_export_hint),
            button = if (ready) stringResource(R.string.settings_export_action) else null,
            outlined = true,
            onClick = { save.pick(context, SettingsFile.NAME) },
        )
        ActionRow(
            key = SettingRow.IMPORT_SETTINGS.key,
            title = stringResource(R.string.settings_import),
            hint = stringResource(R.string.settings_import_hint),
            button = if (ready) stringResource(R.string.settings_import_action) else null,
            outlined = true,
            onClick = {
                // Any file: many apps give a .json file another type, and a wrong one is told apart anyway.
                open.pick(context, ANY_FILE)
            },
        )
    }
    val file = picked
    if (file != null && ready) {
        val found by produceState<SettingsFound?>(null, file) {
            value = withContext(Dispatchers.IO) { SettingsFile.read(context.applicationContext, file.toUri(), state) }
        }
        found?.let { shown ->
            ImportDialog(
                found = shown,
                timelineDays = state.timelineRetentionDays.toInt(),
                onImport = { changes ->
                    picked = null
                    (context.applicationContext as NectarlinkApplication).core.importSettings(changes)
                },
                onDismiss = { picked = null },
            )
        }
    }
}

/** What a settings file changes and leaves out, and whether to import it; or why it can't be. */
@Composable
internal fun ImportDialog(
    found: SettingsFound,
    timelineDays: Int,
    onImport: (Map<CopiedSetting, Any>) -> Unit,
    onDismiss: () -> Unit,
) {
    val settings = found as? SettingsFound.Settings
    val changes = settings?.changes.orEmpty()
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = glassModalContainerColor(),
        title = {
            Text(stringResource(if (settings != null) R.string.settings_import_ask else R.string.settings_import_cant))
        },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                when (found) {
                    is SettingsFound.Problem -> Text(stringResource(problemText(found)))
                    is SettingsFound.Settings -> {
                        Text(
                            if (changes.isEmpty()) {
                                stringResource(R.string.settings_import_same)
                            } else {
                                stringResource(R.string.settings_import_changes, changes.size)
                            },
                            modifier = Modifier.testTag("import-changes"),
                        )
                        val days = changes.entries.firstOrNull { it.key.place == Place.InCore.TIMELINE_DAYS }?.value as? Int
                        if (days != null && CopiedSettings.timelineShrinks(timelineDays, days)) {
                            Text(stringResource(R.string.settings_import_timeline, stringResource(timelineLabel(days.toUInt()))))
                        }
                        if (found.byHand.isNotEmpty()) LeftOut(stringResource(R.string.settings_import_by_hand, names(found.byHand)))
                        if (found.notHere.isNotEmpty()) LeftOut(stringResource(R.string.settings_import_not_here, names(found.notHere)))
                        if (found.turnedOff.isNotEmpty()) {
                            LeftOut(stringResource(R.string.settings_import_turned_off, buttonNames(found.turnedOff)))
                        }
                        if (found.unknown > 0) LeftOut(stringResource(R.string.settings_import_unknown, found.unknown))
                        LeftOut(stringResource(R.string.settings_import_never))
                    }
                }
            }
        },
        confirmButton = {
            if (changes.isNotEmpty()) {
                TextButton(onClick = { onImport(changes) }) { Text(stringResource(R.string.settings_import_action)) }
            } else {
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.settings_import_close)) }
            }
        },
        dismissButton = if (changes.isNotEmpty()) {
            { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } }
        } else {
            null
        },
    )
}

@Composable
private fun LeftOut(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** The settings' names as Settings has them, each once. */
@Composable
private fun names(settings: List<CopiedSetting>): String =
    settings.map { stringResource(it.title) }.distinct().joinToString(", ")

/** Control PC's buttons by the names on them. */
@Composable
private fun buttonNames(buttons: List<PageButton>): String {
    val names = ActNames(LocalResources.current, PcAbilities(id = "", name = ""), ControlPages(emptyList()))
    return buttons.map(names::whole).distinct().joinToString(", ")
}

@StringRes
private fun problemText(problem: SettingsFound.Problem): Int = when (problem) {
    SettingsFound.Problem.UNREADABLE -> R.string.settings_file_unreadable
    SettingsFound.Problem.NOT_SETTINGS -> R.string.settings_file_wrong
    SettingsFound.Problem.FROM_PC -> R.string.settings_file_from_pc
    SettingsFound.Problem.NEWER -> R.string.settings_file_newer
}
