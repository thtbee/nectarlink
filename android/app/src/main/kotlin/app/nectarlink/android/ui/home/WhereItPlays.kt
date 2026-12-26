// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.PHONE_SPEAKER_OUTPUT
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor
import app.nectarlink.core.AudioOutputDevice
import app.nectarlink.core.DeckState
import app.nectarlink.core.PcOutput

/** Online paired PC that can be shown as a destination for this phone's sound (#838). */
@Immutable
internal data class PcSound(
    val id: String,
    val name: String,
    val canPlayPhoneSound: Boolean,
)

/** One row in the "Where it plays" sheet (#838). */
@Immutable
internal data class PlayTarget(
    /** Unique list key across all kinds and devices. */
    val id: String,
    /** Hardware output id on a PC, or paired PC id when routing phone sound. */
    val deviceId: String?,
    val title: String,
    val subtitle: String? = null,
    val selected: Boolean = false,
    val enabled: Boolean = true,
    val isDefaultBadge: Boolean = false,
    val kind: Kind,
) {
    enum class Kind {
        PC_OUTPUT,
        PC_TO_PHONE,
        PHONE_SPEAKER,
        ANDROID_OUTPUT_PICKER,
        PHONE_TO_PC,
    }
}

/** Ordered commands to apply a selection on a PC player's "Where it plays" sheet. */
internal sealed interface PcOutputAction {
    /** Turns off Use phone as speaker (`volume = 200`). */
    data object StopPhoneSpeaker : PcOutputAction

    /** Turns on Use phone as speaker (`volume = 201`). */
    data object StartPhoneSpeaker : PcOutputAction

    /** Makes [outputId] the PC's default audio output. */
    data class SetOutput(val outputId: String) : PcOutputAction
}

/** Ordered commands to apply a selection on a phone player's "Where it plays" sheet. */
internal sealed interface PhoneOutputAction {
    /** Stops playing this phone's sound on a PC. */
    data object StopPhoneSound : PhoneOutputAction

    /** Asks [pcId] to play this phone's sound. */
    data class StartPhoneSoundOnPc(val pcId: String) : PhoneOutputAction

    /** Opens Android's own output switcher for the playing app. */
    data object OpenAndroidOutputPicker : PhoneOutputAction
}

internal const val PC_TO_PHONE_TARGET_ID = "pc:this_phone"
internal const val PHONE_SPEAKER_TARGET_ID = "phone:this_phone"
internal const val PHONE_OTHER_OUTPUTS_TARGET_ID = "phone:other_outputs"

internal fun isStreamingPcToPhone(deck: DeckState): Boolean =
    deck.outputDevices.any { it.id == PHONE_SPEAKER_OUTPUT }

/** Hardware outputs on a PC, without the virtual phone-speaker entry and with unique ids. */
internal fun pcHardwareOutputs(deck: DeckState): List<AudioOutputDevice> =
    deck.outputDevices.filterNot { it.id == PHONE_SPEAKER_OUTPUT }.distinctBy { it.id }

/** The PC's default hardware output, or the first hardware output if none is marked default. */
internal fun pcDefaultOutput(deck: DeckState): AudioOutputDevice? {
    val outputs = pcHardwareOutputs(deck)
    return outputs.firstOrNull { it.isDefault } ?: outputs.firstOrNull()
}

/** Label shown after "Plays on" on a PC player's page. */
internal fun pcPlaysOnName(deck: DeckState, pcName: String, thisPhoneLabel: String): String =
    if (isStreamingPcToPhone(deck)) {
        thisPhoneLabel
    } else {
        pcDefaultOutput(deck)?.name?.takeIf { it.isNotBlank() } ?: pcName
    }

/** Label shown after "Plays on" on a phone player's page. */
internal fun phonePlaysOnName(
    pcs: List<PcSound>,
    soundOnPcId: String?,
    soundOnPcName: String?,
    thisPhoneLabel: String,
): String =
    if (soundOnPcId != null) {
        pcs.firstOrNull { it.id == soundOnPcId }?.name
            ?: soundOnPcName?.takeIf { it.isNotBlank() }
            ?: thisPhoneLabel
    } else {
        thisPhoneLabel
    }

/**
 * Whether the phone player's "Plays on" row has anything to offer: Android's switcher
 * (API 29+), any online paired PC, or an active phone-sound session to stop.
 */
internal fun canShowPhoneWhereItPlays(
    pcs: List<PcSound>,
    soundOnPcId: String?,
    canPickOutput: Boolean,
): Boolean = canPickOutput || pcs.isNotEmpty() || soundOnPcId != null

/**
 * Output targets for a PC player: each hardware output plus This phone.
 * While streaming to the phone, only This phone is ticked even though the PC
 * keeps `isDefault = true` on its hardware output.
 */
internal fun pcTargets(
    deck: DeckState,
    thisPhoneTitle: String = "This phone",
    thisPhoneSubtitle: String = "Stream this PC's sound here",
    levels: List<PcOutput>? = null,
): List<PlayTarget> {
    val streaming = isStreamingPcToPhone(deck)
    return buildList {
        pcListedOutputs(deck, levels).forEach { out ->
            val currentHardware = !streaming && out.isDefault
            add(
                PlayTarget(
                    id = "out:${out.id}",
                    deviceId = out.id,
                    title = out.name,
                    selected = currentHardware,
                    enabled = true,
                    isDefaultBadge = currentHardware,
                    kind = PlayTarget.Kind.PC_OUTPUT,
                ),
            )
        }
        add(
            PlayTarget(
                id = PC_TO_PHONE_TARGET_ID,
                deviceId = PHONE_SPEAKER_OUTPUT,
                title = thisPhoneTitle,
                subtitle = thisPhoneSubtitle,
                selected = streaming,
                enabled = true,
                kind = PlayTarget.Kind.PC_TO_PHONE,
            ),
        )
    }
}

/**
 * Commands to run when [target] is picked for a PC player.
 * Moving from This phone back to a hardware output always stops the phone speaker
 * first, and skips setting the output when that hardware output is already default.
 */
internal fun pcTargetActions(deck: DeckState, target: PlayTarget): List<PcOutputAction> =
    when (target.kind) {
        PlayTarget.Kind.PC_TO_PHONE ->
            if (isStreamingPcToPhone(deck)) emptyList() else listOf(PcOutputAction.StartPhoneSpeaker)
        PlayTarget.Kind.PC_OUTPUT -> {
            val outputId = target.deviceId ?: return emptyList()
            val streaming = isStreamingPcToPhone(deck)
            val alreadyDefault = pcHardwareOutputs(deck).any { it.id == outputId && it.isDefault }
            buildList {
                if (streaming) add(PcOutputAction.StopPhoneSpeaker)
                if (!alreadyDefault) add(PcOutputAction.SetOutput(outputId))
            }
        }
        PlayTarget.Kind.PHONE_SPEAKER,
        PlayTarget.Kind.ANDROID_OUTPUT_PICKER,
        PlayTarget.Kind.PHONE_TO_PC,
        -> emptyList()
    }

/** Output targets for a phone player: This phone, Android's switcher (API 29+), and online PCs. */
internal fun phoneTargets(
    pcs: List<PcSound>,
    soundOnPc: String?,
    canPickOutput: Boolean,
    pendingPcId: String? = null,
    thisPhoneTitle: String = "This phone",
    thisPhoneSubtitle: String = "Speaker or headphones",
    otherOutputsTitle: String = "Other speakers and headphones…",
    pcSubtitle: String = "Play this phone's sound on the PC",
    waitingSubtitle: (pcName: String) -> String = { "Waiting for $it…" },
    disabledSubtitle: (pcName: String) -> String = { "$it doesn't play this phone's sound." },
): List<PlayTarget> = buildList {
    add(
        PlayTarget(
            id = PHONE_SPEAKER_TARGET_ID,
            deviceId = null,
            title = thisPhoneTitle,
            subtitle = thisPhoneSubtitle,
            selected = soundOnPc == null,
            enabled = true,
            kind = PlayTarget.Kind.PHONE_SPEAKER,
        ),
    )
    if (canPickOutput) {
        add(
            PlayTarget(
                id = PHONE_OTHER_OUTPUTS_TARGET_ID,
                deviceId = null,
                title = otherOutputsTitle,
                selected = false,
                enabled = true,
                kind = PlayTarget.Kind.ANDROID_OUTPUT_PICKER,
            ),
        )
    }
    pcs.distinctBy { it.id }.forEach { pc ->
        val active = soundOnPc == pc.id
        val enabled = pc.canPlayPhoneSound || active
        val subtitle = when {
            !enabled -> disabledSubtitle(pc.name)
            pendingPcId == pc.id && !active -> waitingSubtitle(pc.name)
            else -> pcSubtitle
        }
        add(
            PlayTarget(
                id = "pc:${pc.id}",
                deviceId = pc.id,
                title = pc.name,
                subtitle = subtitle,
                selected = active,
                enabled = enabled,
                kind = PlayTarget.Kind.PHONE_TO_PC,
            ),
        )
    }
}

/** Commands to run when [target] is picked for a phone player. */
internal fun phoneTargetActions(soundOnPc: String?, target: PlayTarget): List<PhoneOutputAction> =
    when (target.kind) {
        PlayTarget.Kind.PHONE_SPEAKER ->
            if (soundOnPc != null) listOf(PhoneOutputAction.StopPhoneSound) else emptyList()
        PlayTarget.Kind.ANDROID_OUTPUT_PICKER ->
            listOf(PhoneOutputAction.OpenAndroidOutputPicker)
        PlayTarget.Kind.PHONE_TO_PC -> {
            val pcId = target.deviceId
            when {
                !target.enabled || pcId == null || soundOnPc == pcId -> emptyList()
                soundOnPc != null -> listOf(
                    PhoneOutputAction.StopPhoneSound,
                    PhoneOutputAction.StartPhoneSoundOnPc(pcId),
                )
                else -> listOf(PhoneOutputAction.StartPhoneSoundOnPc(pcId))
            }
        }
        PlayTarget.Kind.PC_OUTPUT, PlayTarget.Kind.PC_TO_PHONE -> emptyList()
    }

/** Entry-point row on a Now playing page that opens [WhereItPlaysSheet]. */
@Composable
internal fun PlaysOnRow(
    where: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val description = stringResource(R.string.media_plays_on_desc, where)
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .semantics {
                role = Role.Button
                contentDescription = description
            },
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                painter = painterResource(NectarIcons.Speaker),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(NectarIconSize.Md),
            )
            Text(
                text = stringResource(R.string.media_plays_on, where),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Icon(
                painter = painterResource(NectarIcons.ChevronRight),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(NectarIconSize.Sm),
            )
        }
    }
}

/**
 * Bottom sheet listing where a PC's or this phone's media can play (#838). With [levels], each
 * of the PC's outputs has its own volume under its name (#1731).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun WhereItPlaysSheet(
    targets: List<PlayTarget>,
    note: String,
    onSelect: (PlayTarget) -> Unit,
    onDismiss: () -> Unit,
    title: String = stringResource(R.string.media_where_title),
    levels: PcOutputLevels? = null,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val titleFocus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        runCatching { titleFocus.requestFocus() }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = glassModalScrimColor(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier
                    .focusRequester(titleFocus)
                    .focusable()
                    .semantics { heading() },
            )
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f, fill = false)
                    .verticalScroll(rememberScrollState())
                    .selectableGroup(),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                targets.forEach { target ->
                    key(target.id) {
                        if (target.kind == PlayTarget.Kind.ANDROID_OUTPUT_PICKER) {
                            OtherOutputsRow(target = target, onClick = { onSelect(target) })
                        } else {
                            TargetRadioRow(
                                target = target,
                                onSelect = { onSelect(target) },
                                output = levels?.of(target.deviceId)?.takeIf { target.kind == PlayTarget.Kind.PC_OUTPUT },
                                levels = levels,
                            )
                        }
                    }
                }
            }
            Text(
                text = note,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FilledTonalButton(
                onClick = onDismiss,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.action_done))
            }
        }
    }
}

@Composable
private fun TargetRadioRow(
    target: PlayTarget,
    onSelect: () -> Unit,
    output: PcOutput? = null,
    levels: PcOutputLevels? = null,
) {
    val containerColor = if (target.selected) {
        MaterialTheme.colorScheme.secondaryContainer
    } else {
        MaterialTheme.colorScheme.surfaceContainerHigh
    }
    val titleColor = when {
        !target.enabled -> MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
        target.selected -> MaterialTheme.colorScheme.onSecondaryContainer
        else -> MaterialTheme.colorScheme.onSurface
    }
    val subtitleColor = when {
        !target.enabled -> MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.72f)
        target.selected -> MaterialTheme.colorScheme.onSecondaryContainer.copy(alpha = 0.8f)
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }

    Surface(
        shape = MaterialTheme.shapes.medium,
        color = containerColor,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(MaterialTheme.shapes.medium)
                    .selectable(
                        selected = target.selected,
                        enabled = target.enabled,
                        role = Role.RadioButton,
                        onClick = onSelect,
                    )
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                RadioButton(
                    selected = target.selected,
                    onClick = null,
                    enabled = target.enabled,
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = target.title,
                        style = MaterialTheme.typography.bodyMedium,
                        color = titleColor,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    target.subtitle?.let { sub ->
                        Text(
                            text = sub,
                            style = MaterialTheme.typography.bodySmall,
                            color = subtitleColor,
                        )
                    }
                }
                if (target.isDefaultBadge) {
                    Spacer(Modifier.width(4.dp))
                    Text(
                        text = stringResource(R.string.pc_audio_default_badge),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }
            // Not part of the choice above it: sliding it doesn't move the sound.
            if (output != null && levels != null) {
                PcOutputVolumeRow(output = output, levels = levels, ink = titleColor)
            }
        }
    }
}

@Composable
private fun OtherOutputsRow(
    target: PlayTarget,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .semantics { role = Role.Button },
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(
                painter = painterResource(NectarIcons.Speaker),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(NectarIconSize.Md),
            )
            Text(
                text = target.title,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Icon(
                painter = painterResource(NectarIcons.ChevronRight),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(NectarIconSize.Sm),
            )
        }
    }
}
