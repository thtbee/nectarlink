// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.saveable.rememberSaveable
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.core.RelayEdit
import app.nectarlink.core.RelayEditResult
import app.nectarlink.core.RelayProbe
import app.nectarlink.core.RelayRegion
import app.nectarlink.core.RelayServer
import app.nectarlink.core.RelaySnapshot
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Settings › Connection › Relay servers: the relays this phone uses when it's away from
 * Wi-Fi, the routes to each device, a check of how fast each answers, your own relays,
 * and every server by region. A page of its own (it was a dialog holding a whole screen).
 */
@Composable
internal fun RelaySettingsPage(awayMode: Boolean) {
    val context = LocalContext.current
    val core = remember(context) { (context.applicationContext as NectarlinkApplication).core }
    var snapshot by remember { mutableStateOf<RelaySnapshot?>(null) }
    var probes by remember { mutableStateOf(emptyMap<String, RelayProbe>()) }
    var checking by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    var address by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<RelayEditResult?>(null) }
    // The servers by who runs them and where; their addresses only when asked for.
    var addresses by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current.lifecycle

    LaunchedEffect(core, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                snapshot = core.relaySnapshot()
                delay(2_000)
            }
        }
    }

    fun edit(url: String, action: RelayEdit) {
        if (editing) return
        editing = true
        scope.launch {
            try {
                val result = core.editRelay(url, action)
                if (result == RelayEditResult.SAVED) {
                    error = null
                    if (action == RelayEdit.ADD) address = ""
                    if (action == RelayEdit.REMOVE) probes = probes - url
                    snapshot = core.relaySnapshot()
                } else {
                    error = result
                }
            } finally {
                editing = false
            }
        }
    }

    val current = snapshot
    if (current == null) {
        PageNote(stringResource(R.string.relay_waiting))
        return
    }
    val names = current.servers.associate { server ->
        val place = stringResource(regionTitle(server.region))
        server.url to if (addresses || server.provider.isEmpty()) server.url else "${server.provider} · $place"
    }
    if (!awayMode) PageNote(stringResource(R.string.relay_away_hint))
    PageNote(stringResource(R.string.relay_selection_hint))
    SettingsGroup(stringResource(R.string.relay_home)) {
        if (current.home.isEmpty()) InfoRow("relay.home", stringResource(R.string.relay_home_empty))
        current.home.forEach { relay ->
            val label = when {
                relay.connected -> R.string.relay_home_connected
                relay.failed -> R.string.relay_home_failed
                else -> R.string.relay_home_connecting
            }
            InfoRow("relay.home.${relay.url}", stringResource(label, names[relay.url] ?: relay.url))
        }
    }
    SettingsGroup(stringResource(R.string.relay_device_routes)) {
        if (current.routes.isEmpty()) InfoRow("relay.routes", stringResource(R.string.relay_routes_empty))
        current.routes.forEach { route ->
            InfoRow("relay.route.${route.device}", stringResource(R.string.relay_route, route.device, names[route.url] ?: route.url))
        }
    }
    SettingsGroup(null) {
        ActionRow(
            key = SettingRow.RELAY_CHECK.key,
            title = stringResource(R.string.relay_check_all),
            button = stringResource(if (checking) R.string.relay_checking else R.string.relay_check_all),
            outlined = true,
            onClick = {
                if (checking) return@ActionRow
                checking = true
                scope.launch {
                    try {
                        probes = core.checkRelays().associateBy { it.url }
                    } finally {
                        checking = false
                    }
                }
            },
        )
        SwitchRow(
            key = "relay.addresses",
            title = stringResource(R.string.relay_show_addresses),
            hint = null,
            checked = addresses,
            onCheckedChange = { addresses = it },
        )
        BlockRow(SettingRow.RELAY_ADD.key) {
            OutlinedTextField(
                modifier = Modifier.fillMaxWidth(),
                value = address,
                onValueChange = { address = it.take(1024) },
                label = { Text(stringResource(R.string.relay_address)) },
                placeholder = { Text("https://relay.example.com") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                error?.let {
                    Text(
                        stringResource(editError(it)),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.weight(1f),
                    )
                } ?: androidx.compose.foundation.layout.Spacer(Modifier.weight(1f))
                FilledTonalButton(
                    enabled = !editing && address.isNotBlank(),
                    onClick = { edit(address, RelayEdit.ADD) },
                ) { Text(stringResource(R.string.relay_add)) }
            }
        }
    }
    current.servers.groupBy { it.region }.forEach { (region, servers) ->
        SettingsGroup(stringResource(regionTitle(region))) {
            servers.forEach { server ->
                RelayServerRow(
                    server = server,
                    addressShown = addresses,
                    probe = probes[server.url],
                    checking = checking,
                    editing = editing,
                    onEdit = { edit(server.url, it) },
                )
            }
        }
    }
}

@Composable
private fun SettingsCardScope.RelayServerRow(
    server: RelayServer,
    addressShown: Boolean,
    probe: RelayProbe?,
    checking: Boolean,
    editing: Boolean,
    onEdit: (RelayEdit) -> Unit,
) {
    val rtt = probe?.rttMs
    val status = when {
        checking -> stringResource(R.string.relay_checking_short)
        probe == null -> stringResource(R.string.relay_not_checked)
        rtt != null -> stringResource(R.string.relay_rtt, rtt.toInt())
        probe.timedOut -> stringResource(R.string.relay_timed_out)
        else -> stringResource(R.string.relay_unreachable)
    }
    SwitchRow(
        key = "relay.server.${server.url}",
        title = server.provider.ifEmpty { server.url },
        hint = if (server.provider.isEmpty() || !addressShown) status else server.url + " · " + status,
        checked = server.enabled,
        enabled = !editing,
        onCheckedChange = { onEdit(if (it) RelayEdit.ENABLE else RelayEdit.DISABLE) },
        action = if (server.region == RelayRegion.CUSTOM) {
            RowAction(stringResource(R.string.timeline_action_remove)) { if (!editing) onEdit(RelayEdit.REMOVE) }
        } else {
            null
        },
    )
}

@StringRes
private fun regionTitle(region: RelayRegion): Int = when (region) {
    RelayRegion.NORTH_AMERICA_EAST -> R.string.relay_region_na_east
    RelayRegion.NORTH_AMERICA_WEST -> R.string.relay_region_na_west
    RelayRegion.EUROPE -> R.string.relay_region_europe
    RelayRegion.ASIA_PACIFIC -> R.string.relay_region_asia_pacific
    RelayRegion.CUSTOM -> R.string.relay_region_custom
}

@StringRes
private fun editError(result: RelayEditResult): Int = when (result) {
    RelayEditResult.INVALID_ADDRESS -> R.string.relay_invalid_address
    RelayEditResult.DUPLICATE -> R.string.relay_duplicate
    RelayEditResult.LIMIT -> R.string.relay_limit
    else -> R.string.relay_save_failed
}
