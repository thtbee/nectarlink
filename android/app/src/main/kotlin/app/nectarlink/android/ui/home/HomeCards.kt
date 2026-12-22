// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.DrawableRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import app.nectarlink.android.ui.kit.Button
import androidx.compose.material3.ButtonDefaults
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.WakeState
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalHomeCardColors
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.bentoWell
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.LocalSendPeer
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import kotlin.math.roundToInt

/**
 * PC identity and connection card (cannot be hidden; holds Disconnect, Wake, Reconnect).
 * - S: compact one-row strip with status dot, name, link/battery summary and primary connection action.
 * - M: name, model, status line, battery badge and header actions.
 * - L: M plus a calm details strip (OS, connection, battery).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PcDeviceCardBody(
    device: Device,
    size: CardSize,
    onWake: (String) -> Unit,
    onSetReconnect: (String, Boolean) -> Unit,
) {
    val isGlass = LocalGlassTheme.current
    val cardColors = LocalHomeCardColors.current
    val ink = LocalContentColor.current
    val fillInk = cardColors?.fillInk ?: ink
    val statusDotColor = if (device.online) {
        cardColors?.active ?: MaterialTheme.colorScheme.primary
    } else {
        cardColors?.inactive ?: MaterialTheme.colorScheme.outline
    }
    val tonal = ButtonDefaults.filledTonalButtonColors(
        containerColor = fillInk.copy(alpha = if (isGlass) 0.14f else 0.10f),
        contentColor = ink,
        disabledContainerColor = ink.copy(alpha = 0.05f),
        disabledContentColor = ink.copy(alpha = 0.38f),
    )

    val statusText = when {
        !device.online && device.wakeState == WakeState.Waking -> stringResource(R.string.wake_waking, device.name)
        !device.online && !device.reconnect -> stringResource(R.string.link_not_reconnecting)
        else -> linkText(device.link)
    }

    if (size == CardSize.S) {
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Spacer(
                modifier = Modifier
                    .size(9.dp)
                    .drawBehind { drawCircle(statusDotColor) },
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = device.name,
                    style = MaterialTheme.typography.titleLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val batteryText = device.battery?.let { b ->
                    if (b.charging) stringResource(R.string.battery_charging, b.level.toInt())
                    else stringResource(R.string.battery_level, b.level.toInt())
                }
                val summary = listOfNotNull(statusText, batteryText).joinToString(" · ")
                Text(
                    text = summary,
                    style = MaterialTheme.typography.bodySmall,
                    color = ink.copy(alpha = 0.80f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            PcConnectionActionButtons(
                device = device,
                ink = ink,
                tonal = tonal,
                onWake = onWake,
                onSetReconnect = onSetReconnect,
            )
        }
        return
    }

    // Two rows on one grid: name and battery, then the link and its button, both ending on
    // the card's right edge.
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    device.name,
                    style = MaterialTheme.typography.headlineMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { heading() },
                )
                device.model?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodyMedium,
                        color = ink.copy(alpha = 0.80f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            device.battery?.let { battery ->
                Text(
                    text = if (battery.charging) {
                        stringResource(R.string.battery_charging, battery.level.toInt())
                    } else {
                        stringResource(R.string.battery_level, battery.level.toInt())
                    },
                    style = MaterialTheme.typography.labelMedium,
                    color = ink,
                    modifier = Modifier
                        .bentoWell(
                            cornerRadius = 14.dp,
                            fillColor = fillInk.copy(alpha = 0.10f),
                        )
                        .padding(horizontal = 10.dp, vertical = 5.dp),
                )
            }
        }
        Spacer(Modifier.height(8.dp))
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            itemVerticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .weight(1f)
                    .widthIn(min = 128.dp),
            ) {
                Spacer(
                    modifier = Modifier
                        .size(10.dp)
                        .padding(1.dp)
                        .drawBehind { drawCircle(statusDotColor) },
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    text = statusText,
                    style = MaterialTheme.typography.labelLarge,
                )
            }
            PcConnectionActionButtons(
                device = device,
                ink = ink,
                tonal = tonal,
                onWake = onWake,
                onSetReconnect = onSetReconnect,
            )
        }
        if (size == CardSize.L) {
            Spacer(Modifier.height(12.dp))
            val osLabel = when (device.os.lowercase()) {
                "windows" -> "Windows"
                "macos", "darwin" -> "macOS"
                "linux" -> "Linux"
                else -> device.os.ifBlank { stringResource(R.string.home_card_pc) }
            }
            val batteryDetail = device.battery?.let { b ->
                if (b.charging) stringResource(R.string.battery_charging, b.level.toInt())
                else stringResource(R.string.battery_level, b.level.toInt())
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .bentoWell(cornerRadius = 16.dp, fillColor = fillInk.copy(alpha = 0.08f))
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                PcDetailStat(
                    label = stringResource(R.string.home_pc_detail_system),
                    value = osLabel,
                    ink = ink,
                    modifier = Modifier.weight(1f),
                )
                PcDetailStat(
                    label = stringResource(R.string.home_pc_detail_connection),
                    value = statusText,
                    ink = ink,
                    modifier = Modifier.weight(1f),
                )
                if (batteryDetail != null) {
                    PcDetailStat(
                        label = stringResource(R.string.home_pc_detail_battery),
                        value = batteryDetail,
                        ink = ink,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
        if (!device.online && device.wakeState == WakeState.Waking) {
            Spacer(Modifier.height(12.dp))
            if (LocalReducedMotion.current) {
                LinearProgressIndicator(progress = { 0.5f }, modifier = Modifier.fillMaxWidth())
            } else {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        } else if (!device.online && device.wakeState == WakeState.TimedOut) {
            Spacer(Modifier.height(12.dp))
            Column(
                Modifier
                    .fillMaxWidth()
                    .bentoWell(cornerRadius = 18.dp, fillColor = fillInk.copy(alpha = 0.08f))
                    .padding(14.dp),
            ) {
                Text(
                    stringResource(R.string.wake_timeout_title, device.name),
                    style = MaterialTheme.typography.titleSmall,
                    color = ink,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    stringResource(R.string.wake_timeout_text, device.name),
                    style = MaterialTheme.typography.bodySmall,
                    color = ink,
                )
            }
        }
    }
}

@Composable
private fun PcDetailStat(label: String, value: String, ink: Color, modifier: Modifier = Modifier) {
    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = ink.copy(alpha = 0.70f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = value,
            style = MaterialTheme.typography.labelLarge,
            color = ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun PcConnectionActionButtons(
    device: Device,
    ink: Color,
    tonal: androidx.compose.material3.ButtonColors,
    onWake: (String) -> Unit,
    onSetReconnect: (String, Boolean) -> Unit,
) {
    if (!device.online && !device.reconnect) {
        FilledTonalButton(
            colors = tonal,
            onClick = { onSetReconnect(device.id, true) },
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 4.dp),
            modifier = Modifier.heightIn(min = 32.dp),
        ) {
            Text(
                stringResource(R.string.action_reconnect),
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
    } else if (!device.online && device.canWake && device.wakeState != WakeState.Waking) {
        FilledTonalButton(
            colors = tonal,
            onClick = { onWake(device.id) },
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 4.dp),
            modifier = Modifier.heightIn(min = 32.dp),
        ) {
            Text(
                stringResource(R.string.action_wake_pc),
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
    }
    if (device.reconnect && device.wakeState != WakeState.Waking) {
        OutlinedButton(
            onClick = { onSetReconnect(device.id, false) },
            border = BorderStroke(1.dp, ink.copy(alpha = 0.35f)),
            colors = ButtonDefaults.outlinedButtonColors(contentColor = ink),
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 4.dp),
            modifier = Modifier.heightIn(min = 32.dp),
        ) {
            Text(
                stringResource(if (device.online) R.string.action_disconnect else R.string.action_stop_reconnecting),
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
    }
}

private data class CardActionTile(
    val id: String,
    val label: String,
    @DrawableRes val icon: Int,
    val enabled: Boolean,
    val primary: Boolean = false,
    val outlined: Boolean = false,
    val onClick: () -> Unit,
)

/**
 * Control card (split from PcCard's Screen section): Control PC, Deck, Desk clock, Webcam.
 * Supports S (icon row) and M (2-column buttons) plus Choose item filtering/order.
 */
@Composable
internal fun ControlCardBody(
    device: Device,
    size: CardSize,
    items: List<String>,
    onRemote: (String) -> Unit,
    onDeck: (String) -> Unit,
    onDesk: (String) -> Unit,
    onWebcam: (String) -> Unit,
) {
    val active = items.ifEmpty {
        HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.CONTROL)?.defaultItems.orEmpty()
    }
    val remoteLabel = stringResource(R.string.action_remote_pc)
    val deckLabel = stringResource(R.string.action_deck_pc)
    val deskLabel = stringResource(R.string.action_desk_pc)
    val webcamLabel = stringResource(R.string.action_webcam_pc)

    val tiles = active.mapNotNull { id ->
        when (id) {
            HomeCardItemIds.REMOTE -> CardActionTile(
                id = id,
                label = remoteLabel,
                icon = NectarIcons.Desktop,
                enabled = device.online,
                primary = true,
                onClick = { onRemote(device.id) },
            )
            HomeCardItemIds.DECK -> CardActionTile(
                id = id,
                label = deckLabel,
                icon = NectarIcons.Dashboard,
                enabled = device.online,
                onClick = { onDeck(device.id) },
            )
            // A bedside clock works while the PC sleeps; it offers Wake then (#1219).
            HomeCardItemIds.DESK -> CardActionTile(
                id = id,
                label = deskLabel,
                icon = NectarIcons.Schedule,
                enabled = true,
                onClick = { onDesk(device.id) },
            )
            HomeCardItemIds.WEBCAM -> CardActionTile(
                id = id,
                label = webcamLabel,
                icon = NectarIcons.Videocam,
                enabled = device.online,
                onClick = { onWebcam(device.id) },
            )
            else -> null
        }
    }

    ActionTilesLayout(tiles = tiles, size = size)
}

/**
 * Send card (split from PcCard's Transfer section): Send files, Send a folder,
 * Send clipboard, Browse PC files, Chat. Supports S (icon row) and M (2-column grid).
 */
@Composable
internal fun SendCardBody(
    device: Device,
    size: CardSize,
    items: List<String>,
    onSendFiles: (String, List<Uri>) -> Unit,
    onSendFolder: (String, Uri) -> Unit,
    onBrowsePcFiles: (String) -> Unit,
    onChat: (String) -> Unit,
) {
    val context = LocalContext.current
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) onSendFiles(device.id, uris)
    }
    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) onSendFolder(device.id, tree)
    }
    val active = items.ifEmpty {
        HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.SEND)?.defaultItems.orEmpty()
    }
    val filesLabel = stringResource(R.string.action_send_files)
    val folderLabel = stringResource(R.string.action_send_folder)
    val clipLabel = stringResource(R.string.action_send_clipboard)
    val browseLabel = stringResource(R.string.action_browse_pc_files)
    val chatLabel = stringResource(R.string.action_chat)

    val tiles = active.mapNotNull { id ->
        when (id) {
            HomeCardItemIds.SEND_FILES -> CardActionTile(
                id = id,
                label = filesLabel,
                icon = NectarIcons.Send,
                enabled = if (device.online) device.has("files.send") else true,
                onClick = { pickFiles.launch(arrayOf("*/*")) },
            )
            HomeCardItemIds.SEND_FOLDER -> CardActionTile(
                id = id,
                label = folderLabel,
                icon = NectarIcons.Folder,
                enabled = if (device.online) device.has("files.send") else true,
                onClick = { pickFolder.launch(null) },
            )
            HomeCardItemIds.SEND_CLIPBOARD -> CardActionTile(
                id = id,
                label = clipLabel,
                icon = NectarIcons.Clipboard,
                enabled = if (device.online) device.usable("clipboard.auto_phone_to_pc") else true,
                onClick = { SendActivity.sendClipboardNow(context, device.id) },
            )
            HomeCardItemIds.BROWSE_PC_FILES -> CardActionTile(
                id = id,
                label = browseLabel,
                icon = NectarIcons.FolderOpen,
                enabled = device.online,
                onClick = { onBrowsePcFiles(device.id) },
            )
            HomeCardItemIds.CHAT -> CardActionTile(
                id = id,
                label = chatLabel,
                icon = NectarIcons.Chat,
                enabled = true,
                onClick = { onChat(device.id) },
            )
            else -> null
        }
    }

    ActionTilesLayout(tiles = tiles, size = size)
}

/**
 * Sound card (split from PcCard's Sound section):
 * - S: compact volume mute + slider + percent row.
 * - M: full Phone as speaker, Phone mic, volume slider/outputs, Phone sound on PC.
 * Offline keeps a calm "When connected" state so nothing jumps on connect.
 */
@Composable
internal fun SoundCardBody(
    device: Device,
    size: CardSize,
    soundOnPcNow: Boolean,
    micOn: Boolean,
    onSetPcAudio: (String, Int?, Boolean?) -> Unit,
    onPhoneSoundOnPc: (String) -> Unit,
    onStopSound: () -> Unit,
    onToggleMic: (Boolean) -> Unit,
) {
    val deckState = device.deckState
    val phoneSoundButton = device.has("mirroring.sound_from_phone") || soundOnPcNow
    if (!device.online || (deckState == null && !phoneSoundButton)) {
        Text(
            text = stringResource(R.string.home_when_connected),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        )
        return
    }
    val ink = MaterialTheme.colorScheme.onSurface
    if (size == CardSize.S) {
        if (deckState != null) {
            var draggingVolume by remember { mutableStateOf<Float?>(null) }
            var lastSentVolume by remember { mutableStateOf(deckState.volume.toInt()) }
            if (draggingVolume == null) lastSentVolume = deckState.volume.toInt()
            val shownVolume = draggingVolume?.roundToInt() ?: deckState.volume.toInt()
            val volumeLabel = stringResource(R.string.pc_audio_volume)
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                IconButton(
                    onClick = { onSetPcAudio(device.id, null, !deckState.muted) },
                    modifier = Modifier.size(32.dp),
                ) {
                    Icon(
                        painter = painterResource(NectarIcons.forMute(deckState.muted)),
                        contentDescription = stringResource(
                            if (deckState.muted) R.string.pc_audio_unmute else R.string.pc_audio_mute,
                        ),
                        tint = ink,
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
                Slider(
                    value = (draggingVolume ?: deckState.volume.toFloat()).coerceIn(0f, 100f),
                    onValueChange = { v ->
                        draggingVolume = v
                        val rounded = v.roundToInt()
                        if (rounded != lastSentVolume) {
                            lastSentVolume = rounded
                            onSetPcAudio(device.id, rounded, null)
                        }
                    },
                    onValueChangeFinished = { draggingVolume = null },
                    valueRange = 0f..100f,
                    colors = SliderDefaults.colors(
                        thumbColor = MaterialTheme.colorScheme.primary,
                        activeTrackColor = MaterialTheme.colorScheme.primary,
                    ),
                    modifier = Modifier
                        .weight(1f)
                        .height(32.dp)
                        .semantics { contentDescription = volumeLabel },
                )
                Text(
                    text = if (deckState.muted) {
                        stringResource(R.string.pc_audio_muted)
                    } else {
                        stringResource(R.string.deck_volume_percent, shownVolume)
                    },
                    style = MaterialTheme.typography.labelMedium,
                    color = ink,
                )
            }
        } else if (phoneSoundButton) {
            FilledTonalButton(
                contentPadding = CardButtonPadding,
                onClick = { if (soundOnPcNow) onStopSound() else onPhoneSoundOnPc(device.id) },
                modifier = Modifier.fillMaxWidth(),
            ) {
                ButtonLabel(
                    stringResource(
                        if (soundOnPcNow) R.string.action_phone_sound_back else R.string.action_phone_sound_on_pc,
                    ),
                )
            }
        }
        return
    }

    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (deckState != null) {
            PcAudioCardSection(
                pcId = device.id,
                pcName = device.name,
                deckState = deckState,
                ink = ink,
                onSetPcAudio = { vol, muted -> onSetPcAudio(device.id, vol, muted) },
                micAvailable = micOn || device.has("media.phone_mic"),
                micOn = micOn,
                onToggleMic = onToggleMic,
            )
        }
        if (phoneSoundButton) {
            FilledTonalButton(
                contentPadding = CardButtonPadding,
                onClick = { if (soundOnPcNow) onStopSound() else onPhoneSoundOnPc(device.id) },
                modifier = Modifier.fillMaxWidth(),
            ) {
                ButtonLabel(
                    stringResource(
                        if (soundOnPcNow) R.string.action_phone_sound_back else R.string.action_phone_sound_on_pc,
                    ),
                )
            }
        }
    }
}

/**
 * System & power card (split from PcCard's System section):
 * Wi-Fi/Bluetooth radios, Record, Ring PC, Unlock, Lock, Sleep, Hibernate, Shutdown, Restart,
 * Screen off. Supports S (icon row), M (full layout), and Choose item filtering/order: it shows
 * the ticked items this PC can do ([systemPowerShown]), in the chosen order.
 */
@Composable
internal fun SystemPowerCardBody(
    device: Device,
    size: CardSize,
    items: List<String>,
    ringing: Boolean,
    onSetPcRadio: (String, Boolean?, Boolean?) -> Unit,
    onRecord: (String) -> Unit,
    onRing: (String, Boolean) -> Unit,
    onUnlock: (String) -> Unit,
    onPower: (String, Boolean) -> Unit,
    onHibernate: (String) -> Unit,
    onShutdown: (String) -> Unit,
    onRestart: (String) -> Unit,
    onScreenOff: (String) -> Unit,
) {
    val active = items.ifEmpty {
        HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.SYSTEM_POWER)?.defaultItems.orEmpty()
    }
    val shown = systemPowerShown(device, active)
    var confirmPowerAction by remember { mutableStateOf<Int?>(null) }

    val recordLabel = stringResource(R.string.action_record_pc)
    val ringLabel = stringResource(if (ringing) R.string.action_stop_ringing else R.string.action_ring_pc)
    val unlockLabel = stringResource(R.string.action_unlock_pc)
    val lockLabel = stringResource(R.string.action_lock_pc)
    val sleepLabel = stringResource(R.string.action_sleep_pc)
    val hibernateLabel = stringResource(R.string.action_hibernate_pc)
    val shutdownLabel = stringResource(R.string.action_shutdown_pc)
    val restartLabel = stringResource(R.string.action_restart_pc)
    val screenOffLabel = stringResource(R.string.action_screen_off_pc)

    fun tile(id: String): CardActionTile? = when (id) {
        HomeCardItemIds.RECORD -> CardActionTile(
            id = id,
            label = recordLabel,
            icon = NectarIcons.Mic,
            enabled = device.online,
            onClick = { onRecord(device.id) },
        )
        HomeCardItemIds.RING -> CardActionTile(
            id = id,
            label = ringLabel,
            icon = NectarIcons.forRing(ringing),
            enabled = device.online,
            onClick = { onRing(device.id, !ringing) },
        )
        HomeCardItemIds.UNLOCK -> CardActionTile(
            id = id,
            label = unlockLabel,
            icon = NectarIcons.LockOpen,
            enabled = device.online,
            outlined = true,
            onClick = { onUnlock(device.id) },
        )
        HomeCardItemIds.LOCK -> CardActionTile(
            id = id,
            label = lockLabel,
            icon = NectarIcons.Lock,
            enabled = device.online,
            outlined = true,
            onClick = { onPower(device.id, false) },
        )
        HomeCardItemIds.SLEEP -> CardActionTile(
            id = id,
            label = sleepLabel,
            icon = NectarIcons.DarkMode,
            enabled = device.online,
            outlined = true,
            onClick = { onPower(device.id, true) },
        )
        HomeCardItemIds.HIBERNATE -> CardActionTile(
            id = id,
            label = hibernateLabel,
            icon = NectarIcons.DarkMode,
            enabled = device.online,
            outlined = true,
            onClick = { onHibernate(device.id) },
        )
        HomeCardItemIds.SHUTDOWN -> CardActionTile(
            id = id,
            label = shutdownLabel,
            icon = NectarIcons.Power,
            enabled = device.online,
            outlined = true,
            onClick = { confirmPowerAction = R.string.action_shutdown_pc },
        )
        HomeCardItemIds.RESTART -> CardActionTile(
            id = id,
            label = restartLabel,
            icon = NectarIcons.Restart,
            enabled = device.online,
            outlined = true,
            onClick = { confirmPowerAction = R.string.action_restart_pc },
        )
        HomeCardItemIds.SCREEN_OFF -> CardActionTile(
            id = id,
            label = screenOffLabel,
            icon = NectarIcons.Desktop,
            enabled = device.online,
            outlined = true,
            onClick = { onScreenOff(device.id) },
        )
        else -> null
    }

    // The radios are switches rather than tiles: they sit where they are in the order, with
    // the tiles before and after them.
    val radiosAt = shown.indexOf(HomeCardItemIds.RADIOS)
    val tilesBefore = (if (radiosAt < 0) shown else shown.take(radiosAt)).mapNotNull(::tile)
    val tilesAfter = (if (radiosAt < 0) emptyList() else shown.drop(radiosAt + 1)).mapNotNull(::tile)

    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (tilesBefore.isNotEmpty()) {
            ActionTilesLayout(tiles = tilesBefore, size = size)
        }
        if (radiosAt >= 0 && size == CardSize.M) {
            PcRadioSwitches(
                pcName = device.name,
                state = device.deckState,
                onSet = { wifi, bluetooth -> onSetPcRadio(device.id, wifi, bluetooth) },
            )
        }
        if (tilesAfter.isNotEmpty()) {
            ActionTilesLayout(tiles = tilesAfter, size = size)
        }
        if (tilesBefore.isEmpty() && tilesAfter.isEmpty() && !device.online) {
            Text(
                text = stringResource(R.string.home_when_connected),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(vertical = 4.dp),
            )
        }
    }

    confirmPowerAction?.let { label ->
        val restart = label == R.string.action_restart_pc
        AlertDialog(
            onDismissRequest = { confirmPowerAction = null },
            containerColor = glassModalContainerColor(),
            title = {
                Text(stringResource(if (restart) R.string.restart_pc_title else R.string.shutdown_pc_title, device.name))
            },
            text = { Text(stringResource(if (restart) R.string.restart_pc_text else R.string.shutdown_pc_text)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmPowerAction = null
                    if (restart) onRestart(device.id) else onShutdown(device.id)
                }) { Text(stringResource(label)) }
            },
            dismissButton = {
                TextButton(onClick = { confirmPowerAction = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}

/**
 * Paired Android phone/tablet card (cannot be hidden).
 * Supports S (compact strip + icon actions), M (full peer card), and Choose item filtering/order.
 */
@Composable
internal fun PeerDeviceCardBody(
    device: Device,
    size: CardSize,
    items: List<String>,
    ringing: Boolean,
    onRing: (String, Boolean) -> Unit,
    onSendFiles: (String, List<Uri>) -> Unit,
    onRemote: (String) -> Unit,
    onChat: (String) -> Unit,
) {
    val context = LocalContext.current
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) onSendFiles(device.id, uris)
    }
    val active = items.ifEmpty {
        HomeLayoutRules.specFor(HomeDeviceKind.PEER, HomeCardIds.PEER)?.defaultItems.orEmpty()
    }
    val kindLabel = stringResource(
        if (device.kind == DeviceKind.TABLET) R.string.peer_kind_tablet else R.string.peer_kind_phone,
    )
    val subLine = "$kindLabel · ${linkText(device.link)}"

    val ringLabel = stringResource(if (ringing) R.string.action_stop_ringing else R.string.action_ring_device)
    val filesLabel = stringResource(R.string.action_send_files)
    val clipLabel = stringResource(R.string.action_send_clipboard)
    val chatLabel = stringResource(R.string.action_chat)
    val controlLabel = stringResource(R.string.peer_control)

    val tiles = active.mapNotNull { id ->
        when (id) {
            HomeCardItemIds.PEER_RING -> CardActionTile(
                id = id,
                label = ringLabel,
                icon = NectarIcons.forRing(ringing),
                enabled = device.online && device.has("pair.ring"),
                onClick = { onRing(device.id, !ringing) },
            )
            HomeCardItemIds.PEER_SEND_FILES -> CardActionTile(
                id = id,
                label = filesLabel,
                icon = NectarIcons.Send,
                enabled = !device.online || device.has("pair.files"),
                onClick = { pickFiles.launch(arrayOf("*/*")) },
            )
            HomeCardItemIds.PEER_SEND_CLIPBOARD -> CardActionTile(
                id = id,
                label = clipLabel,
                icon = NectarIcons.Clipboard,
                enabled = !device.online || device.has("pair.clipboard"),
                onClick = { SendActivity.sendClipboardNow(context, device.id) },
            )
            HomeCardItemIds.PEER_CHAT -> CardActionTile(
                id = id,
                label = chatLabel,
                icon = NectarIcons.Chat,
                enabled = true,
                onClick = { onChat(device.id) },
            )
            HomeCardItemIds.PEER_CONTROL -> if (device.has("pair.control")) {
                CardActionTile(
                    id = id,
                    label = controlLabel,
                    icon = NectarIcons.Desktop,
                    enabled = device.online,
                    onClick = { onRemote(device.id) },
                )
            } else {
                null
            }
            else -> null
        }
    }

    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(
                    device.name,
                    style = if (size == CardSize.S) MaterialTheme.typography.titleMedium else MaterialTheme.typography.titleLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = subLine,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            device.battery?.let { battery ->
                Text(
                    text = if (battery.charging) {
                        stringResource(R.string.battery_charging, battery.level.toInt())
                    } else {
                        stringResource(R.string.battery_level, battery.level.toInt())
                    },
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        if (tiles.isNotEmpty()) {
            ActionTilesLayout(tiles = tiles, size = size)
        }
    }
}

/**
 * LocalSend card body inside [HomeCardFrame]. Paired devices that also answer LocalSend
 * ([pairedHidden]) aren't listed: they send through NectarLink, and a line says so.
 */
@Composable
internal fun LocalSendCardBody(
    peers: List<LocalSendPeer>,
    pairedHidden: Int,
    onSendFiles: (pcId: String, uris: List<Uri>) -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (peers.isEmpty()) {
            Text(
                stringResource(R.string.localsend_card_empty),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else {
            peers.forEach { peer ->
                LocalSendPeerRow(peer = peer, onSendFiles = onSendFiles)
            }
        }
        if (pairedHidden > 0) {
            Text(
                stringResource(R.string.localsend_card_paired_note),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** Clipboard history card body inside [HomeCardFrame] supporting S (one-row strip) and M (today). */
@Composable
internal fun ClipboardCardBody(
    size: CardSize,
    entries: List<ClipboardHistoryEntry>,
    onOpen: () -> Unit,
) {
    val latest = entries.firstOrNull()
    if (latest == null) {
        Text(
            text = stringResource(R.string.clipboard_history_empty),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button, onClick = onOpen)
                .padding(vertical = 4.dp),
        )
        return
    }
    var revealLatest by remember(latest.id) { mutableStateOf(false) }
    val isText = latest.kind == ClipboardItemKind.TEXT
    val preview = when (latest.kind) {
        ClipboardItemKind.TEXT -> if (revealLatest) latest.text else stringResource(R.string.clipboard_preview_hidden)
        ClipboardItemKind.IMAGE -> stringResource(R.string.clipboard_history_image)
    }

    if (size == CardSize.S) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button, onClick = onOpen)
                .padding(vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                painter = painterResource(NectarIcons.Clipboard),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(NectarIconSize.Md),
            )
            Text(
                text = preview,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
        return
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onOpen),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = preview,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        if (isText) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
            ) {
                TextButton(
                    onClick = { revealLatest = !revealLatest },
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                    modifier = Modifier.heightIn(min = 28.dp),
                ) {
                    Text(
                        stringResource(
                            if (revealLatest) R.string.clipboard_preview_hide else R.string.clipboard_preview_reveal,
                        ),
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
            }
        }
    }
}

/** Timeline card body inside [HomeCardFrame] supporting S (one item) and M (recent items). */
@Composable
internal fun TimelineCardBody(
    size: CardSize,
    entries: List<TimelineEntry>,
    onOpen: () -> Unit,
) {
    if (entries.isEmpty()) {
        Text(
            text = stringResource(R.string.timeline_empty),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button, onClick = onOpen)
                .padding(vertical = 4.dp),
        )
        return
    }
    val shownCount = if (size == CardSize.S) 1 else minOf(entries.size, 3)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onOpen),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        entries.take(shownCount).forEach { entry ->
            val isClipText = entry.kind == TimelineKind.CLIP && !isPictureClip(entry)
            val direction = if (entry.incoming) {
                stringResource(R.string.clipboard_history_from, entry.deviceName)
            } else {
                stringResource(R.string.clipboard_history_sent_to, entry.deviceName)
            }
            val titleText = if (isClipText) {
                stringResource(R.string.clipboard_preview_hidden)
            } else {
                timelineTitle(entry)
            }
            val icon = when (entry.kind) {
                TimelineKind.CLIP -> NectarIcons.Clipboard
                TimelineKind.LINK -> NectarIcons.Link
                TimelineKind.MESSAGE -> NectarIcons.Chat
                else -> NectarIcons.Send
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    painter = painterResource(icon),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(NectarIconSize.Md),
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = titleText,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = direction,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/** Calm empty state shown under the PC/Device card when every hideable card is hidden. */
@Composable
internal fun EmptyHomeCard(
    deviceName: String,
    onAddCards: () -> Unit,
    onReset: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    Column(
        modifier = modifier
            .fillMaxWidth()
            .drawWithCache {
                val strokePx = 1.5.dp.toPx()
                val half = strokePx * 0.5f
                val radius = 28.dp.toPx()
                val dash = PathEffect.dashPathEffect(floatArrayOf(12f, 8f), 0f)
                val stroke = Stroke(width = strokePx, pathEffect = dash)
                onDrawBehind {
                    drawRoundRect(
                        color = outlineColor,
                        topLeft = Offset(half, half),
                        size = Size((size.width - strokePx).coerceAtLeast(0f), (size.height - strokePx).coerceAtLeast(0f)),
                        cornerRadius = CornerRadius(radius, radius),
                        style = stroke,
                    )
                }
            }
            .padding(horizontal = 22.dp, vertical = 34.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            painter = painterResource(NectarIcons.Dashboard),
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(NectarIconSize.Xl),
        )
        Spacer(Modifier.height(2.dp))
        Text(
            text = stringResource(R.string.home_empty_title, deviceName),
            style = MaterialTheme.typography.titleMedium,
            textAlign = TextAlign.Center,
        )
        Text(
            text = stringResource(R.string.home_empty_body),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(6.dp))
        Row(
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedButton(onClick = onReset) {
                Text(stringResource(R.string.home_reset))
            }
            Button(onClick = onAddCards) {
                Icon(painterResource(NectarIcons.Add), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                Spacer(Modifier.width(6.dp))
                Text(stringResource(R.string.home_add_cards))
            }
        }
    }
}

/** Shared renderer for Control / Send / System & power / Peer action tiles at S (icon row) or M (2-column grid). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ActionTilesLayout(
    tiles: List<CardActionTile>,
    size: CardSize,
) {
    if (tiles.isEmpty()) return
    if (size == CardSize.S) {
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            tiles.forEach { tile ->
                FilledTonalIconButton(
                    onClick = tile.onClick,
                    enabled = tile.enabled,
                    colors = if (tile.primary) {
                        IconButtonDefaults.filledIconButtonColors(
                            containerColor = MaterialTheme.colorScheme.primary,
                            contentColor = MaterialTheme.colorScheme.onPrimary,
                        )
                    } else {
                        IconButtonDefaults.filledTonalIconButtonColors(
                            containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                            contentColor = MaterialTheme.colorScheme.onSurface,
                        )
                    },
                    modifier = Modifier.size(44.dp),
                ) {
                    Icon(
                        painter = painterResource(tile.icon),
                        contentDescription = tile.label,
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
        }
        return
    }

    val tonalColors = ButtonDefaults.filledTonalButtonColors(
        containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        contentColor = MaterialTheme.colorScheme.onSurface,
    )
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        tiles.chunked(2).forEach { rowTiles ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                rowTiles.forEach { tile ->
                    val btnModifier = Modifier
                        .weight(1f)
                        .heightIn(min = 46.dp)
                    when {
                        tile.primary -> Button(
                            contentPadding = CardButtonPadding,
                            enabled = tile.enabled,
                            onClick = tile.onClick,
                            modifier = btnModifier,
                        ) {
                            Icon(painter = painterResource(tile.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                            Spacer(Modifier.width(6.dp))
                            ButtonLabel(tile.label)
                        }
                        tile.outlined -> OutlinedButton(
                            contentPadding = CardButtonPadding,
                            enabled = tile.enabled,
                            onClick = tile.onClick,
                            modifier = btnModifier,
                        ) {
                            Icon(painter = painterResource(tile.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                            Spacer(Modifier.width(6.dp))
                            ButtonLabel(tile.label)
                        }
                        else -> FilledTonalButton(
                            contentPadding = CardButtonPadding,
                            enabled = tile.enabled,
                            colors = tonalColors,
                            onClick = tile.onClick,
                            modifier = btnModifier,
                        ) {
                            Icon(painter = painterResource(tile.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                            Spacer(Modifier.width(6.dp))
                            ButtonLabel(tile.label)
                        }
                    }
                }
            }
        }
    }
}
