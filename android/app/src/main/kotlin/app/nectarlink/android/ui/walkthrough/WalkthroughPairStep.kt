// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.walkthrough

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import app.nectarlink.android.ui.kit.Button
import androidx.compose.material3.CircularProgressIndicator
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.ui.pairing.KeepUncovered
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.pairing.PairingAskCard
import app.nectarlink.android.ui.pairing.QrScanner
import app.nectarlink.android.ui.pairing.comparedName
import app.nectarlink.android.ui.pairing.pairedDeviceMeans
import app.nectarlink.android.ui.pairing.rememberAnswerReady
import app.nectarlink.android.ui.theme.liquidGlassCard
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.DiscoveredDevice
import app.nectarlink.core.PairingFailure

@Composable
internal fun PairStepContent(
    state: CoreState,
    actions: PairingActions,
    isGlass: Boolean,
    onContinue: () -> Unit,
) {
    var showQrScanner by rememberSaveable { mutableStateOf(false) }

    DisposableEffect(Unit) {
        actions.visible(true)
        onDispose { actions.visible(false) }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = stringResource(R.string.walkthrough_pair_title),
            style = MaterialTheme.typography.headlineSmall,
        )
        Text(
            text = stringResource(R.string.walkthrough_pair_subtitle),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .liquidGlassCard(
                    cornerRadius = 24.dp,
                    isGlass = isGlass,
                    baseColor = MaterialTheme.colorScheme.surfaceContainer,
                    outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
                )
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (state.devices.isNotEmpty()) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = stringResource(R.string.walkthrough_pair_ready_title),
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    StatusPillBadge(
                        label = stringResource(R.string.walkthrough_pair_badge_paired),
                        active = true,
                    )
                }
                state.devices.forEach { dev ->
                    Text(
                        text = stringResource(
                            if (dev.online) R.string.walkthrough_pair_device_online else R.string.walkthrough_pair_device_offline,
                            dev.name,
                        ),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
            }

            when (val p = state.pairing) {
                PairingState.Idle -> {
                    state.pairingAsk?.let { PairingAskCard(it, actions) }
                    Button(
                        onClick = { showQrScanner = !showQrScanner },
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = 46.dp),
                    ) {
                        Text(
                            stringResource(
                                if (showQrScanner) R.string.walkthrough_pair_hide_qr else R.string.walkthrough_pair_scan_qr,
                            ),
                        )
                    }

                    if (showQrScanner) {
                        Text(
                            text = stringResource(R.string.pair_scan_hint),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        QrScanner(
                            onLink = actions::join,
                            modifier = Modifier
                                .fillMaxWidth()
                                .aspectRatio(1f)
                                .clip(MaterialTheme.shapes.extraLarge)
                                .background(MaterialTheme.colorScheme.surfaceContainerHigh),
                        )
                    }

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))

                    Text(
                        text = stringResource(R.string.walkthrough_pair_nearby_heading),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    if (state.discovered.isEmpty()) {
                        Text(
                            text = stringResource(R.string.pair_looking),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        state.discovered.forEach { pc ->
                            NearbyPcWalkthroughRow(pc = pc, onPair = { actions.pairNearby(pc.id) })
                        }
                    }

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))

                    PrivacyPointRow(
                        title = stringResource(R.string.walkthrough_pair_usb_title),
                        detail = stringResource(R.string.walkthrough_pair_usb_hint),
                    )
                }
                PairingState.Joining -> {
                    PairingStatusCard(
                        title = stringResource(R.string.pair_joining),
                        showSpinner = true,
                        actionLabel = stringResource(R.string.action_cancel),
                        onAction = actions::reset,
                    )
                }
                is PairingState.Connecting -> {
                    val peer = state.nameOf(p.peer) ?: stringResource(R.string.your_pc)
                    PairingStatusCard(
                        title = stringResource(R.string.pair_connecting, peer),
                        showSpinner = true,
                        actionLabel = stringResource(R.string.action_cancel),
                        onAction = actions::reset,
                    )
                }
                is PairingState.Comparing -> {
                    val peer = state.comparedName(p) ?: stringResource(R.string.your_pc)
                    VerificationCodeWalkthroughCard(
                        peer = peer,
                        code = p.code,
                        kind = p.kind,
                        confirmed = false,
                        onMatch = { actions.confirm(true) },
                        onReject = { actions.confirm(false) },
                    )
                }
                is PairingState.Confirmed -> {
                    val peer = state.nameOf(p.peer) ?: stringResource(R.string.your_pc)
                    VerificationCodeWalkthroughCard(
                        peer = peer,
                        code = p.code,
                        kind = null,
                        confirmed = true,
                        onMatch = {},
                        onReject = actions::reset,
                    )
                }
                is PairingState.Paired -> {
                    PairingStatusCard(
                        title = stringResource(R.string.pair_done, p.name),
                        showSpinner = false,
                        actionLabel = stringResource(R.string.walkthrough_action_continue),
                        onAction = {
                            actions.reset()
                            onContinue()
                        },
                    )
                }
                is PairingState.Failed -> {
                    val reason = when (p.failure) {
                        PairingFailure.Rejected -> stringResource(R.string.pair_failed_rejected)
                        PairingFailure.Declined -> stringResource(R.string.pair_failed_declined)
                        PairingFailure.Expired -> stringResource(R.string.pair_failed_expired)
                        PairingFailure.Unreachable -> stringResource(R.string.pair_failed_unreachable)
                        PairingFailure.NotPairing -> stringResource(R.string.pair_failed_not_pairing)
                        is PairingFailure.Other -> stringResource(R.string.pair_failed_other)
                    }
                    PairingStatusCard(
                        title = reason,
                        showSpinner = false,
                        actionLabel = stringResource(R.string.action_try_again),
                        onAction = actions::reset,
                    )
                }
            }
        }
    }
}

@Composable
private fun NearbyPcWalkthroughRow(
    pc: DiscoveredDevice,
    onPair: () -> Unit,
) {
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onPair),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                Text(pc.name ?: stringResource(R.string.your_pc), style = MaterialTheme.typography.titleSmall)
                Text(
                    text = stringResource(R.string.walkthrough_pair_nearby_tap),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            FilledTonalButton(onClick = onPair) {
                Text(stringResource(R.string.action_pair))
            }
        }
    }
}

@Composable
private fun VerificationCodeWalkthroughCard(
    peer: String,
    code: String,
    kind: DeviceKind?,
    confirmed: Boolean,
    onMatch: () -> Unit,
    onReject: () -> Unit,
) {
    val spaced = remember(code) { code.chunked(3).joinToString(" ") }
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.secondaryContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = stringResource(R.string.pair_compare_hint, peer),
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
            Text(
                text = spaced,
                style = MaterialTheme.typography.displaySmall.copy(
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.SemiBold,
                ),
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
            if (confirmed) {
                CircularProgressIndicator(modifier = Modifier.size(24.dp), strokeWidth = 2.dp)
                Text(
                    text = stringResource(R.string.pair_waiting, peer),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                )
                TextButton(onClick = onReject) {
                    Text(stringResource(R.string.action_cancel))
                }
            } else {
                KeepUncovered()
                val ready = rememberAnswerReady(code)
                if (kind != null) {
                    Text(
                        text = pairedDeviceMeans(kind),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    OutlinedButton(onClick = onReject, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_codes_differ))
                    }
                    Button(onClick = onMatch, enabled = ready, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_codes_match))
                    }
                }
            }
        }
    }
}

@Composable
private fun PairingStatusCard(
    title: String,
    showSpinner: Boolean,
    actionLabel: String,
    onAction: () -> Unit,
) {
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (showSpinner) {
                CircularProgressIndicator(modifier = Modifier.size(28.dp), strokeWidth = 2.5.dp)
            }
            Text(
                text = title,
                style = MaterialTheme.typography.titleMedium,
            )
            FilledTonalButton(onClick = onAction) {
                Text(actionLabel)
            }
        }
    }
}
