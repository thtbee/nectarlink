// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.heading
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.mirror.PcSoundVolume
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.ui.theme.HIVE_AMOLED_HERO
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalHiveAmoled
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import kotlin.math.roundToInt

@Composable
internal fun Modifier.guideHighlightRing(highlighted: Boolean): Modifier {
    if (!highlighted) return this
    val color = MaterialTheme.colorScheme.primary
    // Over what it points at: that has a background of its own.
    return drawWithContent {
        drawContent()
        val stroke = 2.5.dp.toPx()
        drawRoundRect(
            color = color,
            topLeft = Offset(stroke / 2, stroke / 2),
            size = Size(size.width - stroke, size.height - stroke),
            cornerRadius = CornerRadius(HOME_CARD_RADIUS.toPx()),
            style = Stroke(width = stroke),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun WhatsNewFeaturesGuideCard(
    onOpenGuide: () -> Unit,
    onDismiss: () -> Unit,
) {
    val isGlass = LocalGlassTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 24.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.secondaryContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
            )
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = stringResource(R.string.home_whats_new_guide),
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        Text(
            text = stringResource(R.string.home_guide_card_body),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = onOpenGuide) {
                Text(stringResource(R.string.walkthrough_action_open_guide))
            }
            OutlinedButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_dismiss))
            }
        }
    }
}

/** Asks, now and then after an update, to come chat on the Discord server. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun CommunityInviteCard(onJoin: () -> Unit, onDismiss: () -> Unit) {
    val isGlass = LocalGlassTheme.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 24.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
            )
            .padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        androidx.compose.foundation.layout.Box(
            modifier = Modifier
                .size(48.dp)
                .clip(androidx.compose.foundation.shape.CircleShape)
                .background(MaterialTheme.colorScheme.primaryContainer),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painterResource(NectarIcons.Chat),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onPrimaryContainer,
                modifier = Modifier.size(NectarIconSize.Lg),
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = stringResource(R.string.community_invite_title),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                // The Play build's Discord ask doesn't promise early builds (they're GitHub's).
                text = stringResource(if (BuildConfig.PLAY) R.string.community_invite_text_play else R.string.community_invite_text),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = onJoin) { Text(stringResource(R.string.community_invite_join)) }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.community_invite_later)) }
            }
        }
    }
}

/** "Try Hive, the new theme", with a small window onto the comb in Hive's own colors. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun HiveInviteCard(onTry: () -> Unit, onDismiss: () -> Unit) {
    val isGlass = LocalGlassTheme.current
    val dark = MaterialTheme.colorScheme.surface.luminance() < 0.5f
    val reduced = app.nectarlink.android.ui.theme.LocalReducedMotion.current
    val saving = app.nectarlink.android.ui.theme.rememberPowerSaver()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 24.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
            )
            .padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        androidx.compose.foundation.layout.Box(
            modifier = Modifier
                .size(56.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(if (dark) Tokens.hiveComb.surface else Tokens.hiveWax.surface),
            contentAlignment = Alignment.Center,
        ) {
            app.nectarlink.android.ui.theme.HiveComb(
                dark = dark,
                animate = !reduced && !saving,
                cellDp = 9f,
                origin = { androidx.compose.ui.geometry.Offset(it.width / 2f, it.height / 2f) },
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = stringResource(R.string.hive_invite_title),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = stringResource(R.string.hive_invite_text),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = onTry) { Text(stringResource(R.string.hive_invite_try)) }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.hive_invite_dismiss)) }
            }
        }
    }
}

/** Home without a PC: pairing one is a tap away, and what else there is stays quiet under it. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun NoPairedPcCard(
    onPairNew: () -> Unit,
    onOpenWalkthrough: () -> Unit,
    onOpenFeaturesGuide: () -> Unit,
    highlighted: Boolean = false,
) {
    val isGlass = LocalGlassTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .guideHighlightRing(highlighted)
            .liquidGlassCard(
                cornerRadius = 28.dp,
                isGlass = isGlass,
                baseColor = if (LocalHiveAmoled.current) HIVE_AMOLED_HERO else MaterialTheme.colorScheme.primaryContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(0.24f),
            )
            .padding(22.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text(
            text = stringResource(R.string.home_no_pc_paired),
            style = MaterialTheme.typography.headlineSmall,
            color = MaterialTheme.colorScheme.onPrimaryContainer,
            modifier = Modifier.semantics { heading() },
        )
        Text(
            text = stringResource(R.string.home_no_pc_body),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onPrimaryContainer,
        )
        Spacer(Modifier.height(4.dp))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = onPairNew) {
                Text(stringResource(R.string.home_pair_pc))
            }
            FilledTonalButton(onClick = onOpenWalkthrough) {
                Text(stringResource(R.string.guide_open_walkthrough))
            }
            OutlinedButton(onClick = onOpenFeaturesGuide) {
                Text(stringResource(R.string.guide_title))
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LiveStreamingBanner(
    title: String,
    subtitle: String,
    primaryActionLabel: String,
    onPrimaryAction: () -> Unit,
    secondaryActionLabel: String? = null,
    onSecondaryAction: (() -> Unit)? = null,
    soundLevel: PcSoundVolume.Level? = null,
) {
    var volumeExpanded by rememberSaveable(soundLevel?.pcId) { mutableStateOf(true) }
    val foldedLevel = soundLevel?.takeUnless { volumeExpanded }
    val stopButton: @Composable () -> Unit = {
        Button(
            onClick = onPrimaryAction,
            colors = ButtonDefaults.buttonColors(
                containerColor = MaterialTheme.colorScheme.tertiary,
                contentColor = MaterialTheme.colorScheme.onTertiary,
            ),
        ) {
            Text(primaryActionLabel)
        }
    }
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.tertiaryContainer,
        contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(
                horizontal = if (foldedLevel == null) 20.dp else 14.dp,
                vertical = if (foldedLevel == null) 20.dp else 6.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val dotColor = MaterialTheme.colorScheme.tertiary
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Spacer(
                    modifier = Modifier
                        .size(10.dp)
                        .drawBehind { drawCircle(dotColor) },
                )
                if (foldedLevel != null) {
                    val level = stringResource(R.string.deck_volume_percent, foldedLevel.percent)
                    val volumeLabel = stringResource(R.string.pc_audio_volume)
                    Row(
                        modifier = Modifier.weight(1f).semantics(mergeDescendants = true) {
                            contentDescription = "$title, $volumeLabel $level"
                        },
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            stringResource(R.string.pc_audio_volume),
                            Modifier.weight(1f, fill = false),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        Text(level, style = MaterialTheme.typography.labelLarge)
                    }
                    stopButton()
                } else {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = title,
                            style = MaterialTheme.typography.titleMedium,
                            color = MaterialTheme.colorScheme.onTertiaryContainer,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            text = subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onTertiaryContainer.copy(alpha = 0.85f),
                        )
                    }
                }
                if (soundLevel != null) {
                    IconButton(
                        onClick = { volumeExpanded = !volumeExpanded },
                        // TalkBack says expanded or collapsed in its own words.
                        modifier = Modifier.semantics {
                            if (volumeExpanded) {
                                collapse { volumeExpanded = false; true }
                            } else {
                                expand { volumeExpanded = true; true }
                            }
                        },
                    ) {
                        Icon(
                            painter = painterResource(NectarIcons.ExpandMore),
                            contentDescription = stringResource(R.string.pc_audio_volume),
                            modifier = Modifier.size(NectarIconSize.Xs).graphicsLayer {
                                rotationZ = if (volumeExpanded) 180f else 0f
                            },
                        )
                    }
                }
            }
            if (foldedLevel == null) {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (soundLevel != null) {
                        Column(Modifier.weight(1f)) {
                            var draggingLevel by remember { mutableStateOf<Float?>(null) }
                            val shownLevel = draggingLevel ?: soundLevel.percent.toFloat()
                            val volumeLabel = stringResource(R.string.pc_audio_volume)
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text(volumeLabel, Modifier.weight(1f), style = MaterialTheme.typography.labelMedium)
                                Text(
                                    stringResource(R.string.deck_volume_percent, shownLevel.roundToInt()),
                                    style = MaterialTheme.typography.labelMedium,
                                )
                            }
                            Slider(
                                value = shownLevel,
                                onValueChange = { draggingLevel = it },
                                onValueChangeFinished = {
                                    draggingLevel?.let { PcSoundVolume.setLevel(soundLevel.pcId, it.roundToInt()) }
                                    draggingLevel = null
                                },
                                valueRange = 0f..100f,
                                colors = SliderDefaults.colors(
                                    thumbColor = MaterialTheme.colorScheme.tertiary,
                                    activeTrackColor = MaterialTheme.colorScheme.tertiary,
                                    inactiveTrackColor = MaterialTheme.colorScheme.onTertiaryContainer.copy(alpha = 0.38f),
                                ),
                                modifier = Modifier.fillMaxWidth().semantics { contentDescription = volumeLabel },
                            )
                        }
                    }
                    stopButton()
                    if (secondaryActionLabel != null && onSecondaryAction != null) {
                        OutlinedButton(
                            onClick = onSecondaryAction,
                            colors = ButtonDefaults.outlinedButtonColors(
                                contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
                            ),
                            border = BorderStroke(
                                1.dp,
                                MaterialTheme.colorScheme.onTertiaryContainer.copy(alpha = 0.4f),
                            ),
                        ) {
                            Text(secondaryActionLabel)
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun RingingBanner(from: String, onStop: () -> Unit) {
    Surface(shape = MaterialTheme.shapes.extraLarge, color = MaterialTheme.colorScheme.primary) {
        Row(Modifier.fillMaxWidth().padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (from.isEmpty()) stringResource(R.string.ringing_title_unknown) else stringResource(R.string.ringing_title, from),
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onPrimary,
                modifier = Modifier.weight(1f),
            )
            FilledTonalButton(onClick = onStop) { Text(stringResource(R.string.action_stop_ringing)) }
        }
    }
}

@Composable
internal fun KeyboardBanner(from: String, onStop: () -> Unit) {
    Surface(shape = MaterialTheme.shapes.extraLarge, color = MaterialTheme.colorScheme.secondaryContainer) {
        Row(Modifier.fillMaxWidth().padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(R.string.keyboard_from_pc_banner, from),
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(12.dp))
            Button(onClick = onStop) { Text(stringResource(R.string.keyboard_stop)) }
        }
    }
}

// The PC card's buttons sit two to a row, so the default 24 dp side padding
// leaves too little room for labels like "Browse PC files" on narrow phones.
internal val CardButtonPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 12.dp, vertical = 8.dp)

// One line that shrinks a little on narrow phones or with large font sizes
// before it would ever cut a word off.
@Composable
internal fun ButtonLabel(text: String) {
    val size = LocalTextStyle.current.fontSize.takeIf { it.isSpecified } ?: 14.sp
    Text(
        text,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        autoSize = TextAutoSize.StepBased(minFontSize = 11.sp, maxFontSize = size, stepSize = 0.5.sp),
    )
}
