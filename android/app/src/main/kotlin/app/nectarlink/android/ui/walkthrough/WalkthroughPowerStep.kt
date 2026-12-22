// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.walkthrough

import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.PairingNotification
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.rememberNotificationRequest
import app.nectarlink.android.ui.theme.bentoWell
import app.nectarlink.android.ui.theme.liquidGlassCard
import kotlinx.coroutines.launch

@Composable
internal fun PowerLevelStepContent(
    state: CoreState,
    isGlass: Boolean,
    onAccessChanged: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val requestNotifications = rememberNotificationRequest {
        scope.launch {
            Disclosures.startingElevated(context)
            PairingNotification.show(context)
            if (!Elevated.start()) openDeveloperOptionsFromWalkthrough(context)
            onAccessChanged()
        }
    }
    var showElevatedGuide by rememberSaveable { mutableStateOf(false) }

    val activeTierLabel = stringResource(
        when {
            !state.hideElevated && state.elevated -> R.string.walkthrough_power_elevated_title
            state.inputAccess -> R.string.walkthrough_power_assist_title
            else -> R.string.walkthrough_power_standard_title
        },
    )

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.walkthrough_power_title),
                style = MaterialTheme.typography.headlineSmall,
                modifier = Modifier.weight(1f).padding(end = 12.dp),
            )
            StatusPillBadge(
                label = stringResource(R.string.walkthrough_power_current_badge, activeTierLabel),
                active = true,
            )
        }
        Text(
            text = stringResource(R.string.walkthrough_power_subtitle),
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
            // Tier 1: Standard
            PowerLevelRow(
                title = stringResource(R.string.walkthrough_power_standard_title),
                subtitle = stringResource(R.string.walkthrough_power_standard_sub),
                active = (state.hideElevated || !state.elevated) && !state.inputAccess,
                summary = stringResource(R.string.walkthrough_power_standard_desc),
                actionLabel = null,
                onAction = null,
            )

            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))

            // Tier 2: Assist
            PowerLevelRow(
                title = stringResource(R.string.walkthrough_power_assist_title),
                subtitle = stringResource(R.string.walkthrough_power_assist_sub),
                active = (state.hideElevated || !state.elevated) && state.inputAccess,
                // The system won't run it (HarmonyOS 5 and later, #541): why, and no button.
                summary = stringResource(
                    if (state.assistBlocked) R.string.control_harmony_blocked else R.string.walkthrough_power_assist_desc,
                ),
                actionLabel = if (state.assistBlocked) {
                    null
                } else {
                    stringResource(
                        if (state.inputAccess) R.string.walkthrough_power_assist_manage else R.string.walkthrough_power_assist_open,
                    )
                },
                onAction = if (state.assistBlocked) {
                    null
                } else {
                    { Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) } }
                },
            )

            if (!state.hideElevated) {
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))

                // Tier 3: Elevated
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = stringResource(R.string.walkthrough_power_elevated_title),
                            style = MaterialTheme.typography.titleMedium,
                        )
                        Text(
                            text = stringResource(R.string.walkthrough_power_elevated_sub),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    StatusPillBadge(
                        label = stringResource(
                            if (state.elevated) R.string.walkthrough_power_badge_active else R.string.walkthrough_power_badge_optional,
                        ),
                        active = state.elevated,
                    )
                }
                Text(
                    text = stringResource(R.string.walkthrough_power_elevated_desc),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilledTonalButton(
                        onClick = {
                            Disclosures.before(context, Disclosures.Kind.Elevated) {
                                requestNotifications()
                            }
                        },
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(
                            stringResource(
                                if (state.elevated) R.string.walkthrough_power_elevated_reconnect else R.string.walkthrough_power_elevated_enable,
                            ),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    OutlinedButton(
                        onClick = { showElevatedGuide = !showElevatedGuide },
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(
                            stringResource(
                                if (showElevatedGuide) R.string.walkthrough_power_elevated_hide_steps else R.string.walkthrough_power_elevated_show_steps,
                            ),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                AnimatedVisibility(
                    visible = showElevatedGuide,
                    enter = expandVertically() + fadeIn(),
                    exit = shrinkVertically() + fadeOut(),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 4.dp)
                            .bentoWell(
                                cornerRadius = 16.dp,
                                fillColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                            )
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.walkthrough_power_elevated_steps_heading),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        Text(
                            text = stringResource(R.string.walkthrough_power_elevated_step1),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(
                            text = stringResource(R.string.walkthrough_power_elevated_step2),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(
                            text = stringResource(R.string.walkthrough_power_elevated_step3),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                }
            }
        }
    }
}

@Composable
private fun PowerLevelRow(
    title: String,
    subtitle: String,
    active: Boolean,
    summary: String,
    actionLabel: String?,
    onAction: (() -> Unit)?,
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                )
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            StatusPillBadge(
                label = stringResource(
                    if (active) R.string.walkthrough_power_badge_active else R.string.walkthrough_power_badge_available,
                ),
                active = active,
            )
        }
        Text(
            text = summary,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (actionLabel != null && onAction != null) {
            // Same width and style as the Elevated row's first button, so the actions line up.
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilledTonalButton(onClick = onAction, modifier = Modifier.weight(1f)) {
                    Text(actionLabel, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Spacer(Modifier.weight(1f))
            }
        }
    }
}

private fun openDeveloperOptionsFromWalkthrough(context: Context) {
    val devIntent = Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(devIntent) }.isFailure) {
        runCatching {
            context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}
