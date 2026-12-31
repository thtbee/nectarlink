// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.ui.pairing.KeepUncovered
import app.nectarlink.android.ui.pairing.LocalNetworkHint
import app.nectarlink.android.ui.pairing.PairingActions
import app.nectarlink.android.ui.pairing.PairingAskCard
import app.nectarlink.android.ui.pairing.PairingStep
import app.nectarlink.android.ui.pairing.QrScanner
import app.nectarlink.android.ui.pairing.StillTrying
import app.nectarlink.android.ui.pairing.comparedName
import app.nectarlink.android.ui.pairing.pairedDeviceMeans
import app.nectarlink.android.ui.pairing.pairingTrouble
import app.nectarlink.android.ui.pairing.rememberAnswerReady
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.DiscoveredDevice

@Composable
internal fun PairStepContent(
    state: CoreState,
    actions: PairingActions,
    onContinue: () -> Unit,
) {
    var showQrScanner by rememberSaveable { mutableStateOf(false) }

    // While the step shows, as on the pairing screen: not behind the home screen or with the screen off.
    LifecycleStartEffect(Unit) {
        actions.visible(true)
        onStopOrDispose { actions.visible(false) }
    }

    StepPage(
        title = stringResource(R.string.walkthrough_pair_title),
        subtitle = stringResource(R.string.walkthrough_pair_subtitle),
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
                            .align(Alignment.CenterHorizontally)
                            .widthIn(max = 320.dp)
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
                if (state.discovered.isEmpty() && !state.localNetwork) {
                    LocalNetworkHint()
                } else if (state.discovered.isEmpty()) {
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
                    mayBeSlow = true,
                    actionLabel = stringResource(R.string.action_cancel),
                    onAction = actions::reset,
                )
            }
            is PairingState.Connecting -> {
                val peer = state.nameOf(p.peer) ?: stringResource(R.string.your_pc)
                PairingStatusCard(
                    title = stringResource(R.string.pair_connecting, peer),
                    showSpinner = true,
                    mayBeSlow = true,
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
                val trouble = pairingTrouble(p.failure, actions)
                PairingStatusCard(
                    title = trouble.text,
                    detail = trouble.detail,
                    showSpinner = false,
                    actionLabel = trouble.steps.first().label,
                    onAction = trouble.steps.first().run,
                    more = trouble.steps.drop(1),
                )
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
                    fontFamily = LocalAppFonts.current.mono,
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
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    OutlinedButton(onClick = onReject) {
                        Text(stringResource(R.string.action_codes_differ))
                    }
                    Button(onClick = onMatch, enabled = ready) {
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
    detail: String? = null,
    mayBeSlow: Boolean = false,
    more: List<PairingStep> = emptyList(),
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
            if (detail != null) {
                Text(
                    text = detail,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (mayBeSlow) StillTrying()
            FilledTonalButton(onClick = onAction) {
                Text(actionLabel)
            }
            more.forEach { step -> TextButton(onClick = step.run) { Text(step.label) } }
        }
    }
}
