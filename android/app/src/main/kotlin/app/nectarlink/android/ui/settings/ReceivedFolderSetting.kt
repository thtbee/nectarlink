// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.content.ComponentName
import android.content.Context
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import app.nectarlink.android.R
import app.nectarlink.android.files.ReceivedFolder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** An app that shows folders, as the picker lists it. */
private class FolderApp(val app: ReceivedFolder.App, val label: String, val icon: ImageBitmap?)

/**
 * Settings › Files and photos › Show received files in (#1162): the app that Show in
 * folder opens, from a received file's notification or the Timeline. Android's
 * Downloads list by default; a picked app that's gone counts as none, as it does for
 * the notification.
 */
@Composable
internal fun ReceivedFolderPage() {
    val context = LocalContext.current
    var chosen by remember { mutableStateOf(ReceivedFolder.chosen(context)) }
    val downloads = stringResource(R.string.settings_received_folder_downloads)
    val chosenName = remember(chosen) { chosen?.let { labelOf(context, it) } }
    val apps by produceState<List<FolderApp>?>(null) {
        value = withContext(Dispatchers.IO) { folderApps(context) }
    }
    fun pick(app: ReceivedFolder.App?) {
        ReceivedFolder.choose(context, app)
        chosen = app?.component
    }
    PageNote(stringResource(R.string.settings_received_folder_hint), Modifier.padding(top = 2.dp))
    SettingsGroup(null) {
        Column(Modifier.selectableGroup().padding(vertical = 4.dp)) {
            FolderChoice(downloads, icon = null, selected = chosenName == null) { pick(null) }
            apps?.forEach { found ->
                FolderChoice(found.label, found.icon, selected = found.app.component == chosen) { pick(found.app) }
            }
        }
    }
    if (apps?.isEmpty() == true) PageNote(stringResource(R.string.settings_received_folder_none))
}

/** The picked app's name for Settings' summaries, or null for Android's Downloads. */
@Composable
internal fun receivedFolderName(context: Context, refresh: SettingsPage? = null): String? {
    val chosen = remember(context, refresh) { ReceivedFolder.chosen(context) } ?: return null
    val name by produceState<String?>(null, context, chosen) {
        value = withContext(Dispatchers.IO) { labelOf(context, chosen) }
    }
    return name
}

@Composable
private fun FolderChoice(label: String, icon: ImageBitmap?, selected: Boolean, onPick: () -> Unit) {
    RadioOption(
        label = label,
        selected = selected,
        onSelect = onPick,
        leading = if (icon != null) {
            { Image(icon, contentDescription = null, modifier = Modifier.size(28.dp)) }
        } else {
            null
        },
    )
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
