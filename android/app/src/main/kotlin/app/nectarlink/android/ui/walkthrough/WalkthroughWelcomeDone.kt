// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.walkthrough

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState

@Composable
internal fun WelcomeStepContent() {
    StepPage(
        title = stringResource(R.string.walkthrough_welcome_title),
        subtitle = stringResource(R.string.walkthrough_welcome_subtitle),
    ) {
        Text(
            text = stringResource(R.string.walkthrough_welcome_card_heading),
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.primary,
        )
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
    val powerLevelText = stringResource(
        when {
            !state.hideElevated && state.elevated -> R.string.walkthrough_done_power_elevated
            state.inputAccess -> R.string.walkthrough_done_power_assist
            else -> R.string.walkthrough_done_power_standard
        },
    )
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
