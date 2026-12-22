// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.provider.Settings
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.AlertDialog
import app.nectarlink.android.ui.kit.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.banking.AssistOffer
import app.nectarlink.android.banking.AssistOnDemand
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.banking.BankingServiceChoice
import app.nectarlink.android.banking.BankingServiceChoices
import app.nectarlink.android.banking.OpenWithPauseActivity
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** An app the user can choose: package, name and a small icon. */
private data class Choosable(val pkg: String, val label: String, val icon: ImageBitmap?)

/** Settings › Control › Pause for banking apps. */
@Composable
internal fun BankingPauseAccess(hideElevated: Boolean = false) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val elevatedState by Elevated.state.collectAsStateWithLifecycle()
    var elevatedSetUp by remember(elevatedState) { mutableStateOf(Elevated.isSetUp()) }
    var chosen by remember { mutableStateOf(BankingPause.apps(context)) }
    var canChange by remember(elevatedState) { mutableStateOf(BankingPause.canChangeSettings(context)) }
    var usage by remember { mutableStateOf(BankingPause.hasUsageAccess(context)) }
    var background by remember { mutableStateOf(Preferences.isBackgroundServiceEnabled(context)) }
    var picking by remember { mutableStateOf(false) }
    val paused by BankingPause.paused.collectAsStateWithLifecycle()
    val shortfall by BankingPause.shortfall.collectAsStateWithLifecycle()
    val assistOnDemandEnabled by AssistOnDemand.enabled.collectAsStateWithLifecycle()
    val assistOfferPending by AssistOnDemand.bankingOfferPending.collectAsStateWithLifecycle()

    fun refreshUsageAccess() {
        usage = BankingPause.hasUsageAccess(context)
        if (!usage) {
            scope.launch {
                repeat(10) {
                    delay(100)
                    if (BankingPause.hasUsageAccess(context)) {
                        usage = true
                        return@launch
                    }
                }
            }
        }
    }
    // Permissions can change in Settings while NectarLink is in the background.
    LifecycleResumeEffect(Unit) {
        elevatedSetUp = Elevated.isSetUp()
        canChange = BankingPause.canChangeSettings(context)
        usage = BankingPause.hasUsageAccess(context)
        background = Preferences.isBackgroundServiceEnabled(context)
        onPauseOrDispose {}
    }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                Text(stringResource(R.string.banking_title), style = MaterialTheme.typography.titleSmall)
                Text(
                    if (chosen.isEmpty()) {
                        stringResource(R.string.banking_text)
                    } else {
                        pluralStringResource(R.plurals.banking_chosen, chosen.size, chosen.size)
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            // Play: what seeing the app in front means, before anything asks for usage access.
            OutlinedButton(onClick = { Disclosures.before(context, Disclosures.Kind.UsageAccess) { picking = true } }) {
                Text(stringResource(R.string.banking_choose))
            }
        }

        if (chosen.isNotEmpty()) {
            when {
                !canChange -> Note(stringResource(R.string.banking_needs_elevated))
                !usage -> Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                    Note(stringResource(R.string.banking_needs_usage), Modifier.weight(1f).padding(end = 12.dp))
                    Button(onClick = {
                        Disclosures.before(context, Disclosures.Kind.UsageAccess) {
                            // Through Elevated when it's running, else Android's own page.
                            if (!Elevated.grantUsageAccess()) openUsageAccessSettings(context)
                            refreshUsageAccess()
                        }
                    }) { Text(stringResource(R.string.action_allow)) }
                }
                paused -> Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                    Note(
                        stringResource(
                            if (shortfall == BankingPause.Shortfall.PARTLY) R.string.banking_partly_paused else R.string.banking_paused_now,
                        ),
                        Modifier.weight(1f).padding(end = 12.dp),
                    )
                    TextButton(onClick = { BankingPause.resume(context) }) {
                        Text(stringResource(R.string.banking_turn_back_on))
                    }
                }
                // The pause runs in the background service, which stops with the app.
                !background -> Note(stringResource(R.string.banking_needs_background))
                shortfall == BankingPause.Shortfall.NOTHING -> Note(stringResource(R.string.banking_not_paused))
            }
            if (AssistOffer.shouldShowCard(
                    pending = assistOfferPending,
                    hasAppsNow = chosen.isNotEmpty(),
                    assistOnDemandEnabled = assistOnDemandEnabled,
                    elevatedSetUp = elevatedSetUp,
                    // The Play build grants the permission once it's on (AssistOffer.settingsReachable).
                    canChangeSettings = AssistOffer.settingsReachable(canChange, BuildConfig.PLAY),
                    hideElevated = hideElevated,
                )
            ) {
                AssistOnDemandOfferCard(
                    onTurnOn = { AssistOnDemand.acceptBankingOffer(context) },
                    onNotNow = { AssistOnDemand.dismissBankingOffer(context) },
                )
            }
            val localeTags = LocalConfiguration.current.locales.toLanguageTags()
            val canPin = remember(context) { OpenWithPauseActivity.canPin(context) }
            // Look up names and render icons off the main thread; drop removed or stale entries immediately.
            val described by produceState(
                initialValue = Triple(context, localeTags, emptyList<Choosable>()),
                key1 = chosen,
                key2 = context,
                key3 = localeTags,
            ) {
                value = if (value.first === context && value.second == localeTags) {
                    Triple(context, localeTags, value.third.filter { it.pkg in chosen })
                } else {
                    Triple(context, localeTags, emptyList())
                }
                val loaded = withContext(Dispatchers.IO) { describe(context, chosen) }
                value = Triple(context, localeTags, loaded)
            }
            // The shortcut is what works for apps that check as they start, so it comes first.
            if (canPin) Text(stringResource(R.string.banking_shortcut_hint), style = MaterialTheme.typography.bodyMedium)
            val visibleApps = if (described.first === context && described.second == localeTags) {
                described.third.filter { it.pkg in chosen }
            } else {
                emptyList()
            }
            for (app in visibleApps) {
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                    AppIcon(app.icon)
                    Text(
                        app.label,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.weight(1f).padding(horizontal = 12.dp),
                    )
                    if (canPin) {
                        TextButton(onClick = { OpenWithPauseActivity.pin(context, app.pkg, app.label) }) {
                            Text(stringResource(R.string.banking_shortcut))
                        }
                    }
                }
            }
            Note(stringResource(R.string.banking_cant_change))
            // GitHub and F-Droid builds on Android 12 and later (BankingServiceChoices.available).
            if (BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && BankingServiceChoices.available) {
                OtherAccessibilityAccess(paused)
            }
        }
    }

    if (picking) {
        AppPicker(
            initial = chosen,
            onDone = { picked ->
                val hadAppsBefore = chosen.isNotEmpty()
                picking = false
                BankingPause.setApps(context, picked)
                chosen = picked
                AssistOnDemand.onBankingAppsChanged(
                    context = context,
                    hadAppsBefore = hadAppsBefore,
                    hasAppsNow = picked.isNotEmpty(),
                    hideElevated = hideElevated,
                )
                // Elevated can let NectarLink see the app in front right away.
                if (picked.isNotEmpty() && !BankingPause.hasUsageAccess(context)) {
                    Elevated.grantUsageAccess()
                    refreshUsageAccess()
                }
                // The Play build's Elevated gives itself the secure settings only for what uses
                // them; the card follows once they're granted.
                if (picked.isNotEmpty()) {
                    Elevated.grantSecureSettings { canChange = BankingPause.canChangeSettings(context) }
                }
            },
            onCancel = { picking = false },
        )
    }
}

@Composable
private fun OtherAccessibilityAccess(paused: Boolean) {
    val context = LocalContext.current
    var picking by remember { mutableStateOf(false) }
    var saved by remember { mutableStateOf(BankingPause.selectedOtherServices(context)) }
    // Says which services a pause turns off, by name (#1187).
    val chosen by produceState(initialValue = emptyList<BankingServiceChoice>(), key1 = saved) {
        value = withContext(Dispatchers.IO) { BankingServiceChoices.chosen(context, saved) }
    }
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth().settingsRow(SettingRow.BANKING_SERVICES.key)) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.banking_other_accessibility_title), style = MaterialTheme.typography.titleSmall)
            Note(
                stringResource(
                    if (chosen.isEmpty()) R.string.banking_other_accessibility_none else R.string.banking_other_accessibility_chosen,
                ),
            )
        }
        OutlinedButton(onClick = { picking = true }, enabled = !paused) {
            Text(stringResource(R.string.banking_other_accessibility_choose))
        }
    }
    for (service in chosen) {
        Text(service.label, style = MaterialTheme.typography.bodyMedium)
    }
    Note(stringResource(R.string.banking_other_accessibility_text))
    if (!picking) return

    val choices by produceState<List<BankingServiceChoice>?>(initialValue = null, key1 = context) {
        // Installed ones too, so a service that's off right now can be chosen and isn't dropped (#1187).
        value = withContext(Dispatchers.IO) { BankingServiceChoices.pickable(context) }
    }
    var selected by remember { mutableStateOf(saved) }
    AlertDialog(
        onDismissRequest = { picking = false },
        title = { Text(stringResource(R.string.banking_other_accessibility_title)) },
        text = {
            val services = choices
            when {
                services == null -> CircularProgressIndicator()
                services.isEmpty() -> Note(stringResource(R.string.banking_other_accessibility_empty))
                else -> LazyColumn(Modifier.heightIn(max = 360.dp)) {
                    items(services, key = { it.component }) { service ->
                        val checked = service.component in selected
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth().toggleable(
                                value = checked,
                                role = Role.Checkbox,
                                onValueChange = { on ->
                                    selected = if (on) selected + service.component else selected - service.component
                                },
                            ),
                        ) {
                            Checkbox(checked = checked, onCheckedChange = null, modifier = Modifier.padding(12.dp))
                            Text(service.label, modifier = Modifier.weight(1f))
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = choices != null,
                onClick = {
                    val available = choices.orEmpty().map { it.component }
                    val picked = selected.intersect(available.toSet())
                    BankingPause.setSelectedOtherServices(context, picked)
                    saved = picked
                    picking = false
                },
            ) { Text(stringResource(R.string.action_done)) }
        },
        dismissButton = { TextButton(onClick = { picking = false }) { Text(stringResource(R.string.action_cancel)) } },
    )
}

@Composable
private fun AssistOnDemandOfferCard(onTurnOn: () -> Unit, onNotNow: () -> Unit) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            verticalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.padding(14.dp),
        ) {
            Text(
                stringResource(R.string.banking_assist_offer_title),
                style = MaterialTheme.typography.titleSmall,
            )
            Text(
                stringResource(R.string.banking_assist_offer_text),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Button(onClick = onTurnOn) { Text(stringResource(R.string.action_turn_on)) }
                TextButton(onClick = onNotNow) { Text(stringResource(R.string.action_not_now)) }
            }
        }
    }
}

@Composable
private fun AppPicker(initial: Set<String>, onDone: (Set<String>) -> Unit, onCancel: () -> Unit) {
    val context = LocalContext.current
    // Every app's name and icon: read away from the main thread, which they
    // held for the whole time the dialog took to open.
    val apps by produceState<List<Choosable>?>(initialValue = null) {
        value = withContext(Dispatchers.Default) { launchableApps(context) }
    }
    var selected by remember { mutableStateOf(initial) }
    var query by remember { mutableStateOf("") }
    val shown = apps.orEmpty().filter { query.isBlank() || it.label.contains(query.trim(), ignoreCase = true) }
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(stringResource(R.string.banking_pick_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = query,
                    onValueChange = { query = it },
                    singleLine = true,
                    label = { Text(stringResource(R.string.banking_search)) },
                    modifier = Modifier.fillMaxWidth(),
                )
                if (apps == null) {
                    Row(
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.fillMaxWidth().height(120.dp),
                    ) { CircularProgressIndicator() }
                }
                LazyColumn(Modifier.heightIn(max = 360.dp)) {
                    items(shown, key = { it.pkg }) { app ->
                        val on = app.pkg in selected
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier
                                .fillMaxWidth()
                                .toggleable(value = on, role = Role.Checkbox) { now ->
                                    selected = if (now) selected + app.pkg else selected - app.pkg
                                }
                                .heightIn(min = 48.dp)
                                .padding(vertical = 4.dp),
                        ) {
                            Checkbox(checked = on, onCheckedChange = null)
                            AppIcon(app.icon)
                            Text(app.label, modifier = Modifier.padding(start = 12.dp))
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = { onDone(selected) }) { Text(stringResource(R.string.action_done)) } },
        dismissButton = { TextButton(onClick = onCancel) { Text(stringResource(R.string.action_cancel)) } },
    )
}

@Composable
private fun AppIcon(icon: ImageBitmap?) {
    if (icon != null) Image(icon, contentDescription = null, modifier = Modifier.size(28.dp))
}

@Composable
private fun Note(text: String, modifier: Modifier = Modifier) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = modifier)
}

/** Apps with a launcher icon, by name, NectarLink left out. */
private fun launchableApps(context: Context): List<Choosable> {
    val manager = context.packageManager
    val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
    @Suppress("DEPRECATION")
    val found = manager.queryIntentActivities(launcher, 0)
    return found.map { it.activityInfo }
        .filter { it.packageName != context.packageName }
        .distinctBy { it.packageName }
        .map { info -> Choosable(info.packageName, info.loadLabel(manager).toString().trim(), iconOf(manager, info.packageName)) }
        .sortedBy { it.label.lowercase() }
}

/** The chosen apps that are still installed, by name. */
private fun describe(context: Context, packages: Set<String>): List<Choosable> {
    val manager = context.packageManager
    return packages.mapNotNull { pkg ->
        runCatching {
            val info = manager.getApplicationInfo(pkg, 0)
            Choosable(pkg, manager.getApplicationLabel(info).toString(), iconOf(manager, pkg))
        }.getOrNull()
    }.sortedBy { it.label.lowercase() }
}

private fun iconOf(manager: PackageManager, pkg: String): ImageBitmap? =
    runCatching { manager.getApplicationIcon(pkg).toBitmap(96, 96).asImageBitmap() }.getOrNull()

private fun openUsageAccessSettings(context: Context) {
    runCatching {
        context.startActivity(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}
