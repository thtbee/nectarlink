// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.net.Uri
import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import app.nectarlink.android.clipboard.looksSecret
import app.nectarlink.android.core.CapabilityIds
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.kit.panelRadius
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.LocalSendPeer
import app.nectarlink.core.TimelineEntry

/**
 * A PC card made of actions (Control, Send): the ticked ones as tiles, in their order. Any
 * action can sit on either card, so one that moved to the PC's own card can be ticked back.
 */
@Composable
internal fun PcActionsCardBody(
    cardId: String,
    device: Device,
    size: CardSize,
    items: List<String>,
    ringing: Boolean,
    actions: PcActions,
) {
    val shown = items.ifEmpty { HomeLayoutRules.specFor(HomeDeviceKind.PC, cardId)?.defaultItems.orEmpty() }
    PcTiles(device = device, ringing = ringing, actions = actions) { tile ->
        ActionTiles(tiles = shown.mapNotNull { tile(it) }, size = size)
    }
}

/**
 * What a card says with nothing to show: that it comes with the connection, or, once the PC is
 * connected and has said what it offers, that its app doesn't have this ([offered]).
 */
@StringRes
internal fun nothingToShow(device: Device, offered: Boolean): Int =
    if (device.online && device.features.isNotEmpty() && !offered) R.string.error_unsupported else R.string.home_when_connected

/**
 * Sound card:
 * - S: compact volume mute + slider + percent row.
 * - M: full Phone as speaker, Phone mic, volume slider/outputs, Phone sound on PC.
 * Offline keeps a calm "When connected" state so nothing jumps on connect ([nothingToShow]).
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
            text = stringResource(nothingToShow(device, device.usable(CapabilityIds.DECK_ACTIONS))),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        )
        return
    }
    if (size == CardSize.S) {
        if (deckState != null) {
            PcVolumeRow(
                deckState = deckState,
                onSetPcAudio = { volume, muted -> onSetPcAudio(device.id, volume, muted) },
            )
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
 * System & power card: Wi-Fi and Bluetooth as switches, and Unlock, Lock, Power and whatever else
 * was ticked. It shows the ticked items this PC can do ([systemPowerShown]), in the chosen order.
 */
@Composable
internal fun SystemPowerCardBody(
    device: Device,
    size: CardSize,
    items: List<String>,
    ringing: Boolean,
    actions: PcActions,
    onSetPcRadio: (String, Boolean?, Boolean?) -> Unit,
) {
    val active = items.ifEmpty {
        HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.SYSTEM_POWER)?.defaultItems.orEmpty()
    }
    val shown = systemPowerShown(device, active)
    // The radios are switches rather than tiles: they sit where they are in the order, with
    // the tiles before and after them.
    val radiosAt = shown.indexOf(HomeCardItemIds.RADIOS)
    PcTiles(device = device, ringing = ringing, actions = actions) { tile ->
        val before = (if (radiosAt < 0) shown else shown.take(radiosAt)).mapNotNull { tile(it) }
        val after = (if (radiosAt < 0) emptyList() else shown.drop(radiosAt + 1)).mapNotNull { tile(it) }
        Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            ActionTiles(tiles = before, size = size)
            // Named, so at Small too: an icon alone wouldn't say which is on.
            if (radiosAt >= 0) {
                PcRadioSwitches(
                    pcName = device.name,
                    state = device.deckState,
                    onSet = { wifi, bluetooth -> onSetPcRadio(device.id, wifi, bluetooth) },
                )
            }
            ActionTiles(tiles = after, size = size)
            if (shown.isEmpty()) {
                Text(
                    text = stringResource(nothingToShow(device, offered = false)),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 4.dp),
                )
            }
        }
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
            HomeCardItemIds.PEER_RING -> HomeTile(
                id = id,
                label = ringLabel,
                icon = NectarIcons.forRing(ringing),
                enabled = device.online && device.has("pair.ring"),
                onClick = { onRing(device.id, !ringing) },
            )
            HomeCardItemIds.PEER_SEND_FILES -> HomeTile(
                id = id,
                label = filesLabel,
                icon = NectarIcons.Send,
                enabled = !device.online || device.has("pair.files"),
                onClick = { pickFiles.launch(arrayOf("*/*")) },
            )
            HomeCardItemIds.PEER_SEND_CLIPBOARD -> HomeTile(
                id = id,
                label = clipLabel,
                icon = NectarIcons.Clipboard,
                enabled = !device.online || device.has("pair.clipboard"),
                onClick = { SendActivity.sendClipboardNow(context, device.id) },
            )
            HomeCardItemIds.PEER_CHAT -> HomeTile(
                id = id,
                label = chatLabel,
                icon = NectarIcons.Chat,
                enabled = true,
                onClick = { onChat(device.id) },
            )
            HomeCardItemIds.PEER_CONTROL -> if (device.has("pair.control")) {
                HomeTile(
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
            ActionTiles(tiles = tiles, size = size)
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
    onAllowUnencrypted: (id: String) -> Unit = {},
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
                LocalSendPeerRow(peer = peer, onSendFiles = onSendFiles, onAllowUnencrypted = onAllowUnencrypted)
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

/** The last thing copied, with a way to see it when it looks secret. A tap opens the history. */
@Composable
internal fun ClipboardCardBody(
    size: CardSize,
    entries: List<ClipboardHistoryEntry>,
    onOpen: () -> Unit,
) {
    val latest = entries.firstOrNull()
    if (latest == null) {
        EmptyRow(stringResource(R.string.clipboard_history_empty), onOpen)
        return
    }
    val context = LocalContext.current
    val hidden = remember(latest.id, latest.text) {
        latest.kind == ClipboardItemKind.TEXT && looksSecret(latest.text)
    }
    var revealed by remember(latest.id) { mutableStateOf(false) }
    val text = when {
        latest.kind == ClipboardItemKind.IMAGE -> stringResource(R.string.clipboard_history_image)
        hidden && !revealed -> stringResource(R.string.clip_hidden)
        else -> latest.text
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        HistoryRow(
            icon = NectarIcons.Clipboard,
            title = text,
            meta = if (size == CardSize.S) {
                null
            } else {
                "${clipDirection(latest.incoming, latest.deviceName)} · ${shortWhen(context, latest.timestamp)}"
            },
            titleLines = if (size == CardSize.S) 1 else 2,
            onClick = onOpen,
            modifier = Modifier.weight(1f),
        )
        if (hidden) {
            TextButton(onClick = { revealed = !revealed }) {
                Text(stringResource(if (revealed) R.string.clipboard_preview_hide else R.string.clipboard_preview_reveal))
            }
        }
    }
}

/** The latest things that moved between the devices: one at Small, three at Medium. */
@Composable
internal fun TimelineCardBody(
    size: CardSize,
    entries: List<TimelineEntry>,
    onOpen: () -> Unit,
) {
    if (entries.isEmpty()) {
        EmptyRow(stringResource(R.string.timeline_empty), onOpen)
        return
    }
    val context = LocalContext.current
    Column(modifier = Modifier.fillMaxWidth()) {
        entries.take(if (size == CardSize.S) 1 else 3).forEach { entry ->
            val hidden = remember(entry.id, entry.title, entry.detail) { isSecretEntry(entry) }
            var revealed by remember(entry.id) { mutableStateOf(false) }
            val concealed = hidden && !revealed
            HistoryRow(
                icon = timelineIcon(entry),
                title = if (concealed) stringResource(R.string.clip_hidden) else timelineTitle(entry),
                meta = listOfNotNull(
                    clipDirection(entry.incoming, entry.deviceName),
                    shortWhen(context, entry.timestamp),
                    entry.sizeBytes.toLong().takeIf { it > 0 }?.let { Formatter.formatShortFileSize(context, it) },
                    if (concealed) stringResource(R.string.clip_hidden_hint) else null,
                ).joinToString(" · "),
                titleLines = 1,
                onClick = { if (concealed) revealed = true else onOpen() },
            )
        }
    }
}

@Composable
private fun EmptyRow(text: String, onOpen: () -> Unit) {
    Text(
        text = text,
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onOpen)
            .heightIn(min = 48.dp)
            .wrapContentHeight(Alignment.CenterVertically),
    )
}

@Composable
private fun HistoryRow(
    @DrawableRes icon: Int,
    title: String,
    meta: String?,
    titleLines: Int,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(
            painter = painterResource(icon),
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(NectarIconSize.Md),
        )
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = titleLines,
                overflow = TextOverflow.Ellipsis,
            )
            if (meta != null) {
                Text(
                    text = meta,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** Calm empty state shown under the PC/Device card when every hideable card is hidden. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun EmptyHomeCard(
    deviceName: String,
    onAddCards: () -> Unit,
    onReset: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    val corner = panelRadius()
    Column(
        modifier = modifier
            .fillMaxWidth()
            .drawWithCache {
                val strokePx = 1.5.dp.toPx()
                val half = strokePx * 0.5f
                val radius = corner.toPx()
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
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
            verticalArrangement = Arrangement.spacedBy(8.dp),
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
