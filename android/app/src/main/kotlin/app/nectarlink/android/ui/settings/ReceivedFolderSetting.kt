// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import android.content.ComponentName
import android.content.Context
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import app.nectarlink.android.R
import app.nectarlink.android.files.ReceivedFolder
import app.nectarlink.android.ui.theme.glassModalContainerColor
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** An app that shows folders, as the picker lists it. */
private class FolderApp(val app: ReceivedFolder.App, val label: String, val icon: ImageBitmap?)

/** The app that shows where files from a PC are (#1162): Android's Downloads list by default. */
@Composable
internal fun ReceivedFolderSetting() {
    val context = LocalContext.current
    var chosen by remember { mutableStateOf(ReceivedFolder.chosen(context)) }
    var picking by remember { mutableStateOf(false) }
    val downloads = stringResource(R.string.settings_received_folder_downloads)
    // A picked app that's gone counts as none, as it does for the notification.
    val chosenName = remember(chosen) { chosen?.let { labelOf(context, it) } }
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button) { picking = true }
            .padding(vertical = 4.dp),
    ) {
        Text(stringResource(R.string.settings_received_folder), style = MaterialTheme.typography.titleSmall)
        Text(chosenName ?: downloads, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.primary)
        Text(
            stringResource(R.string.settings_received_folder_hint),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    if (picking) {
        val apps by produceState<List<FolderApp>?>(null) {
            value = withContext(Dispatchers.IO) { folderApps(context) }
        }
        fun pick(app: ReceivedFolder.App?) {
            ReceivedFolder.choose(context, app)
            chosen = app?.component
            picking = false
        }
        AlertDialog(
            onDismissRequest = { picking = false },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.settings_received_folder)) },
            text = {
                Column(Modifier.heightIn(max = 420.dp).verticalScroll(rememberScrollState())) {
                    FolderChoice(downloads, icon = null, selected = chosenName == null) { pick(null) }
                    apps?.forEach { found ->
                        FolderChoice(found.label, found.icon, selected = found.app.component == chosen) { pick(found.app) }
                    }
                    if (apps?.isEmpty() == true) {
                        Text(
                            stringResource(R.string.settings_received_folder_none),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 8.dp),
                        )
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { picking = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

@Composable
private fun FolderChoice(label: String, icon: ImageBitmap?, selected: Boolean, onPick: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .selectable(selected = selected, role = Role.RadioButton, onClick = onPick)
            .padding(vertical = 10.dp),
    ) {
        RadioButton(selected = selected, onClick = null)
        Spacer(Modifier.width(12.dp))
        if (icon != null) {
            Image(icon, contentDescription = null, modifier = Modifier.size(28.dp))
            Spacer(Modifier.width(12.dp))
        }
        Text(label, style = MaterialTheme.typography.bodyLarge)
    }
}

/** The apps that can show a folder, by name. */
private fun folderApps(context: Context): List<FolderApp> {
    val manager = context.packageManager
    return ReceivedFolder.apps(context).map { app ->
        FolderApp(
            app,
            app.info.loadLabel(manager).toString().trim(),
            runCatching { app.info.loadIcon(manager).toBitmap(96, 96).asImageBitmap() }.getOrNull(),
        )
    }.sortedBy { it.label.lowercase() }
}

/** The picked app's name, or `null` when it's gone. */
@Suppress("DEPRECATION")
private fun labelOf(context: Context, component: ComponentName): String? = runCatching {
    val manager = context.packageManager
    manager.getActivityInfo(component, 0).loadLabel(manager).toString().trim()
}.getOrNull()
