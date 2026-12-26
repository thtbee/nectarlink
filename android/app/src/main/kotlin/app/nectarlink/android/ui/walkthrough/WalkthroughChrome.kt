// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.bentoWell

@Composable
internal fun WalkthroughTopProgressRow(
    currentStep: WalkthroughStep,
    onSelectStep: (WalkthroughStep) -> Unit,
    onSkip: () -> Unit,
) {
    val totalSteps = WalkthroughStep.entries.size
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.weight(1f).selectableGroup(),
        ) {
            WalkthroughStep.entries.forEach { item ->
                val active = item.index <= currentStep.index
                val color = if (active) {
                    MaterialTheme.colorScheme.primary
                } else {
                    MaterialTheme.colorScheme.surfaceContainerHighest
                }
                val named = stringResource(R.string.walkthrough_step_named, item.index + 1, totalSteps, stringResource(item.titleRes))
                // The bar is thin, what a finger can hit is not.
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .weight(1f)
                        .height(48.dp)
                        .selectable(selected = item == currentStep, role = Role.Tab) { onSelectStep(item) }
                        .semantics { contentDescription = named }
                        .padding(horizontal = 3.dp),
                ) {
                    Box(Modifier.fillMaxWidth().height(6.dp).bentoWell(cornerRadius = 3.dp, fillColor = color))
                }
            }
        }
        if (currentStep != WalkthroughStep.Done) {
            TextButton(
                onClick = onSkip,
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
            ) {
                Text(stringResource(R.string.walkthrough_action_skip))
            }
        }
    }
}

@Composable
internal fun WalkthroughFooterBar(
    step: WalkthroughStep,
    hasPairedPc: Boolean,
    onBack: (() -> Unit)?,
    onNext: () -> Unit,
    onOpenFeaturesGuide: () -> Unit,
    onFinish: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 12.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (onBack != null) {
            OutlinedButton(
                onClick = onBack,
                modifier = Modifier.heightIn(min = 46.dp),
                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 10.dp),
            ) {
                Text(
                    text = stringResource(R.string.walkthrough_action_back),
                    maxLines = 1,
                    softWrap = false,
                )
            }
        }
        if (step == WalkthroughStep.Done) {
            Box(
                modifier = Modifier.weight(1f),
                contentAlignment = Alignment.CenterEnd,
            ) {
                FilledTonalButton(
                    onClick = onOpenFeaturesGuide,
                    modifier = Modifier.heightIn(min = 46.dp),
                    contentPadding = PaddingValues(horizontal = 14.dp, vertical = 10.dp),
                ) {
                    Text(
                        text = stringResource(R.string.walkthrough_action_open_guide),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Button(
                onClick = onFinish,
                modifier = Modifier.heightIn(min = 46.dp),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 10.dp),
            ) {
                Text(
                    text = stringResource(R.string.walkthrough_action_done),
                    maxLines = 1,
                    softWrap = false,
                )
            }
        } else {
            Spacer(Modifier.weight(1f))
            val primaryLabelRes = when (step) {
                WalkthroughStep.Welcome -> R.string.walkthrough_action_get_started
                WalkthroughStep.Pair -> if (hasPairedPc) {
                    R.string.walkthrough_action_continue
                } else {
                    R.string.walkthrough_action_pair_later
                }
                else -> R.string.walkthrough_action_continue
            }
            Button(
                onClick = onNext,
                modifier = Modifier.heightIn(min = 46.dp),
            ) {
                Text(
                    text = stringResource(primaryLabelRes),
                    maxLines = 1,
                    softWrap = false,
                )
            }
        }
    }
}

@Composable
internal fun StatusPillBadge(
    label: String,
    active: Boolean,
) {
    val bg = if (active) {
        MaterialTheme.colorScheme.primary.copy(alpha = 0.16f)
    } else {
        MaterialTheme.colorScheme.surfaceContainerHighest
    }
    val fg = if (active) {
        MaterialTheme.colorScheme.primary
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }
    Text(
        text = label,
        style = MaterialTheme.typography.labelSmall,
        color = fg,
        maxLines = 1,
        softWrap = false,
        modifier = Modifier
            .bentoWell(cornerRadius = if (LocalGraphiteTheme.current) 3.dp else 10.dp, fillColor = bg)
            .padding(horizontal = 8.dp, vertical = 4.dp),
    )
}
