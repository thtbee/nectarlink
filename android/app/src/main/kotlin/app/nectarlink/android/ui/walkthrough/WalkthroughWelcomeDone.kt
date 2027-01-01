// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.diag.Reports
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.ShizukuElevated
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun WelcomeStepContent() {
    StepPage(
        title = stringResource(R.string.walkthrough_welcome_title),
        subtitle = stringResource(R.string.walkthrough_welcome_subtitle),
    ) {
        PrivacyPointRow(
            title = stringResource(R.string.walkthrough_welcome_tls_title),
            detail = stringResource(R.string.walkthrough_welcome_tls_body),
        )
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
        PrivacyPointRow(
            title = stringResource(R.string.walkthrough_welcome_lan_title),
            detail = stringResource(R.string.walkthrough_welcome_lan_body),
        )
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
        PrivacyPointRow(
            title = stringResource(R.string.walkthrough_welcome_local_title),
            detail = stringResource(R.string.walkthrough_welcome_local_body),
        )
    }
}

@Composable
internal fun PrivacyPointRow(
    title: String,
    detail: String,
) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(
            text = title,
            style = MaterialTheme.typography.titleSmall,
        )
        Text(
            text = detail,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** How the running helper was started. */
internal enum class ElevatedStart {
    WIRELESS, USB, ROOT, SHIZUKU;

    companion object {
        fun of(root: Boolean, shizuku: Boolean, cable: Boolean): ElevatedStart = when {
            root -> ROOT
            shizuku -> SHIZUKU
            cable -> USB
            else -> WIRELESS
        }
    }
}

/** "Elevated", with how it was started. */
@Composable
private fun elevatedText(): String {
    val context = LocalContext.current
    val start = ElevatedStart.of(root = Elevated.rootActive, shizuku = Elevated.shizukuActive, cable = Elevated.cableHelper != null)
    // Shizuku or Shevery, whichever this phone has.
    val shizuku by produceState(ShizukuElevated.App.Shizuku, context) {
        withContext(Dispatchers.IO) { ShizukuElevated.app(context) }?.let { value = it }
    }
    val how = when (start) {
        ElevatedStart.WIRELESS -> return stringResource(R.string.walkthrough_done_power_elevated)
        ElevatedStart.USB -> "USB"
        ElevatedStart.ROOT -> "root"
        ElevatedStart.SHIZUKU -> stringResource(shizuku.label)
    }
    return "${stringResource(R.string.walkthrough_power_elevated_title)} ($how)"
}

@Composable
internal fun DoneStepContent(
    state: CoreState,
    postNotifGranted: Boolean,
) {
    val noPcText = stringResource(R.string.walkthrough_done_no_pc)
    val pairedText = if (state.devices.isNotEmpty()) {
        state.devices.joinToString(", ") { it.name }
    } else {
        noPcText
    }
    val powerLevelText = when {
        !state.hideElevated && state.elevated -> elevatedText()
        state.inputAccess -> stringResource(R.string.walkthrough_done_power_assist)
        else -> stringResource(R.string.walkthrough_done_power_standard)
    }
    val notifLabel = stringResource(R.string.walkthrough_perm_notif_title)
    val batteryLabel = stringResource(R.string.walkthrough_perm_battery_title)
    val callsLabel = stringResource(R.string.walkthrough_perm_calls_title)
    val smsLabel = stringResource(R.string.walkthrough_perm_sms_title)
    val photosLabel = stringResource(R.string.walkthrough_perm_photos_title)
    val storageLabel = stringResource(R.string.walkthrough_perm_storage_title)
    val assistLabel = stringResource(R.string.walkthrough_perm_access_title)
    val noneGrantedText = stringResource(R.string.walkthrough_done_no_permissions)

    val grantedPermissions = buildList {
        if (state.notificationAccess && postNotifGranted) add(notifLabel)
        if (state.backgroundUnrestricted) add(batteryLabel)
        if (state.callAccess) add(callsLabel)
        if (state.smsAccess) add(smsLabel)
        if (state.photoAccess) add(photosLabel)
        if (state.storageAllFilesAccess || state.storageSafFolders.isNotEmpty()) add(storageLabel)
        if (state.inputAccess) add(assistLabel)
    }
    val permissionsSummary = if (grantedPermissions.isEmpty()) {
        noneGrantedText
    } else {
        grantedPermissions.joinToString(", ")
    }

    StepPage(
        title = stringResource(R.string.walkthrough_done_title),
        subtitle = stringResource(R.string.walkthrough_done_subtitle),
    ) {
        Text(
            text = stringResource(R.string.walkthrough_done_summary_heading),
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.primary,
        )
        PrivacyPointRow(
            title = stringResource(R.string.walkthrough_done_paired_label),
            detail = pairedText,
        )
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
        PrivacyPointRow(
            title = stringResource(R.string.walkthrough_done_power_label),
            detail = powerLevelText,
        )
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
        PrivacyPointRow(
            title = stringResource(R.string.walkthrough_done_permissions_label),
            detail = permissionsSummary,
        )
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
        if (BuildConfig.PLAY) {
            DailyCountChoice()
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
        }
        Text(
            text = stringResource(R.string.walkthrough_done_try_heading),
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.primary,
        )
        Text(
            text = stringResource(R.string.walkthrough_done_try_1),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(
            text = stringResource(R.string.walkthrough_done_try_2),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** The Google Play build's daily count: off unless it's switched on here or in Settings. */
@Composable
private fun DailyCountChoice() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(Reports.dailyCountOn(context)) }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier.fillMaxWidth().toggleable(value = on, role = Role.Switch) {
            on = it
            Reports.setDailyCount(context, it)
        },
    ) {
        Column(Modifier.weight(1f)) {
            PrivacyPointRow(
                title = stringResource(R.string.settings_daily_count_title),
                detail = stringResource(R.string.settings_daily_count_body),
            )
        }
        Switch(checked = on, onCheckedChange = null)
    }
}
