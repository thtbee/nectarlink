// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.content.Context
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor
import app.nectarlink.core.whatsNewJson
import app.nectarlink.core.whatsNewMarkSeen
import app.nectarlink.core.whatsNewNoteStart
import app.nectarlink.core.whatsNewPending
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/**
 * What's new (#461), as on the PC: the changes since the last look, one short
 * line each, read from the changelog this build was made from, in Chinese where
 * it's translated (the core does that, and keeps what was seen). It never opens
 * by itself; a dot on Home's What's new button says an update brought something
 * new, and opening it clears the dot.
 */
internal object WhatsNew {
    private const val PREFS = "whats_new"
    private const val VERSION_CODE = "version_code"

    private val _pending = MutableStateFlow(false)
    val pending: StateFlow<Boolean> = _pending.asStateFlow()

    data class Group(val title: String, val items: List<String>, val more: Int)
    data class Summary(val version: String, val highlights: Boolean, val groups: List<Group>, val pc: List<Group>)

    private fun dir(context: Context): String =
        context.noBackupFilesDir.resolve("whats-new").apply { mkdirs() }.absolutePath

    /**
     * When the app opens: after an update, the dot shows if it brought
     * something not seen; on a fresh install, everything counts as seen.
     */
    suspend fun onAppOpened(context: Context) = withContext(Dispatchers.IO) {
        val app = context.applicationContext
        runCatching {
            val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val before = prefs.getLong(VERSION_CODE, 0L)
            val now = BuildConfig.VERSION_CODE.toLong()
            val updated = if (before == 0L) {
                // The first build with What's new: an update if the app was
                // here before it, by the install times.
                val info = app.packageManager.getPackageInfo(app.packageName, 0)
                info.lastUpdateTime > info.firstInstallTime
            } else {
                before != now
            }
            if (before != now) {
                whatsNewNoteStart(dir(app), updated)
                prefs.edit().putLong(VERSION_CODE, now).apply()
            }
            _pending.value = whatsNewPending(dir(app))
        }
    }

    /** Opened: what to show, and the dot goes. */
    suspend fun open(context: Context): Summary? = withContext(Dispatchers.IO) {
        runCatching {
            val dir = dir(context.applicationContext)
            // From the screen's context: the application's may not follow the app's own language.
            val language = context.resources.configuration.locales[0]?.toLanguageTag().orEmpty()
            val summary = parse(whatsNewJson(dir, language))
            whatsNewMarkSeen(dir)
            _pending.value = false
            summary
        }.getOrNull()
    }

    private fun parse(json: String): Summary {
        val root = JSONObject(json)
        return Summary(
            // A test build's notes are the next release's: it isn't that version yet.
            version = root.optString("version").takeIf { BuildConfig.VERSION_NAME.startsWith(it) }.orEmpty(),
            highlights = root.optString("mode") == "highlights",
            groups = groups(root.optJSONArray("groups")),
            pc = groups(root.optJSONArray("pc")),
        )
    }

    private fun groups(from: JSONArray?): List<Group> = List(from?.length() ?: 0) { i ->
        val g = from!!.getJSONObject(i)
        val items = g.optJSONArray("items")
        Group(
            title = g.optString("title"),
            items = List(items?.length() ?: 0) { items!!.getString(it) },
            more = g.optInt("more"),
        )
    }
}

/**
 * Opens What's new: returns what to call, and shows the sheet once it's
 * called. Home's button and its More options menu (#1173) both use it.
 */
@Composable
internal fun rememberWhatsNewOpener(): () -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var summary by remember { mutableStateOf<WhatsNew.Summary?>(null) }
    var open by remember { mutableStateOf(false) }
    if (open) {
        WhatsNewSheet(summary, onDismiss = { open = false })
    }
    return remember(context, scope) {
        {
            scope.launch {
                summary = WhatsNew.open(context)
                open = true
            }
        }
    }
}

/** The dot that says an update brought something new. */
@Composable
internal fun WhatsNewDot(modifier: Modifier = Modifier) {
    Box(
        modifier
            .size(7.dp)
            .background(MaterialTheme.colorScheme.primary, CircleShape),
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun WhatsNewSheet(summary: WhatsNew.Summary?, onDismiss: () -> Unit) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    // What only the PC has is there to look at, folded.
    var pcShown by remember { mutableStateOf(false) }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = glassModalScrimColor(),
    ) {
        LazyColumn(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            item(key = "title") {
                Row(verticalAlignment = Alignment.Bottom, modifier = Modifier.padding(bottom = 4.dp)) {
                    Text(stringResource(R.string.update_whats_new), style = MaterialTheme.typography.titleLarge)
                    if (!summary?.version.isNullOrEmpty()) {
                        Text(
                            summary!!.version,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(start = 8.dp, bottom = 3.dp),
                        )
                    }
                }
            }
            val groups = summary?.groups.orEmpty()
            if (groups.isEmpty() && summary?.pc.isNullOrEmpty()) {
                item(key = "empty") {
                    Text(
                        stringResource(R.string.whats_new_empty),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            changes("", groups, summary?.highlights == true)
            val pc = summary?.pc.orEmpty()
            if (pc.isNotEmpty()) {
                item(key = "pc") {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 8.dp)
                            .toggleable(value = pcShown, role = Role.Button, onValueChange = { pcShown = it })
                            .heightIn(min = 48.dp),
                    ) {
                        Text(stringResource(R.string.whats_new_on_pc), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                        val turn by animateFloatAsState(if (pcShown) 180f else 0f, Motion.standard(), label = "whats_new_pc")
                        Icon(
                            painterResource(NectarIcons.ExpandMore),
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(NectarIconSize.Md).graphicsLayer { rotationZ = turn },
                        )
                    }
                }
                if (pcShown) changes("pc-", pc, summary?.highlights == true)
            }
            item(key = "link") {
                // The release notes are on GitHub, with its APKs: not linked from the Play build.
                if (!BuildConfig.PLAY) TextButton(
                    onClick = {
                        Link.open(context, Link.RELEASES)
                        scope.launch { sheetState.hide() }.invokeOnCompletion { onDismiss() }
                    },
                    modifier = Modifier.padding(top = 8.dp),
                ) {
                    Icon(
                        painterResource(NectarIcons.OpenExternal),
                        contentDescription = null,
                        modifier = Modifier.size(NectarIconSize.Sm),
                    )
                    Spacer(Modifier.size(8.dp))
                    Text(stringResource(R.string.whats_new_release_notes))
                }
                Spacer(Modifier.height(16.dp))
            }
        }
    }
}

/** The groups' lines, with [prefix] before their keys. */
private fun LazyListScope.changes(prefix: String, groups: List<WhatsNew.Group>, highlights: Boolean) {
    groups.forEachIndexed { index, group ->
        item(key = "${prefix}head$index") {
            Text(
                if (highlights) stringResource(R.string.whats_new_in_this_version) else groupTitle(group.title),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(top = if (index == 0) 4.dp else 12.dp),
            )
        }
        // By position: two lines can read the same, and LazyColumn throws on a repeated key.
        itemsIndexed(group.items, key = { at, _ -> "${prefix}item$index:$at" }) { _, line ->
            Row(verticalAlignment = Alignment.Top) {
                Box(
                    Modifier
                        .padding(top = 8.dp, end = 10.dp)
                        .size(4.dp)
                        .background(MaterialTheme.colorScheme.onSurfaceVariant, CircleShape),
                )
                Text(line, style = MaterialTheme.typography.bodyMedium)
            }
        }
        if (group.more > 0) {
            item(key = "${prefix}more$index") {
                Text(
                    stringResource(R.string.whats_new_more, group.more),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 14.dp),
                )
            }
        }
    }
}

@Composable
private fun groupTitle(title: String): String = when (title) {
    "New" -> stringResource(R.string.whats_new_group_new)
    "Changed" -> stringResource(R.string.whats_new_group_changed)
    "Fixed" -> stringResource(R.string.whats_new_group_fixed)
    else -> title
}
