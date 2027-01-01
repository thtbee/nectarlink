// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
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
import app.nectarlink.android.clipboard.looksSecret
import app.nectarlink.android.core.CapabilityIds
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.files.ANY_FILE
import app.nectarlink.android.files.pick
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.core.Device
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.LocalSendPeer
import app.nectarlink.core.TimelineEntry

/**
 * A PC card made of actions: Control (Control PC, Deck, Desk clock, Webcam) and Send (files, a
 * folder, the clipboard, the PC's files, Chat), the ticked ones in their order.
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
                ink = MaterialTheme.colorScheme.onSurface,
                sliderColors = SliderDefaults.colors(
                    thumbColor = MaterialTheme.colorScheme.primary,
                    activeTrackColor = MaterialTheme.colorScheme.primary,
                ),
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
                ink = MaterialTheme.colorScheme.onSurface,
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
 * System & power card: Wi-Fi/Bluetooth radios, brightness, Record, Ring PC, Unlock, Lock, Sleep, Hibernate,
 * Shutdown, Restart, Screen off. Supports S (icon row), M (full layout), and Choose item
 * filtering/order: it shows the ticked items this PC can do ([systemPowerShown]), in the chosen order.
 */
@Composable
internal fun SystemPowerCardBody(
    device: Device,
    size: CardSize,
    items: List<String>,
    ringing: Boolean,
    actions: PcActions,
    onSetPcRadio: (String, Boolean?, Boolean?) -> Unit,
    onSetPcBrightness: (String, String, Int) -> Unit,
) {
    val active = items.ifEmpty {
        HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.SYSTEM_POWER)?.defaultItems.orEmpty()
    }
    // At Small only when there's nothing else: a row of icons has no place for switches and sliders.
    val controls = size == CardSize.M || systemPowerShown(device, active - SYSTEM_POWER_CONTROLS).isEmpty()
    val displays = if (controls && HomeCardItemIds.BRIGHTNESS in active && brightnessOffered(device)) {
        rememberPcBacklights(device.id)
    } else {
        null
    }
    val shown = systemPowerShown(device, active, displays)
    PcTiles(device = device, ringing = ringing, actions = actions) { tile ->
        Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            for (row in systemPowerRows(if (controls) shown else shown - SYSTEM_POWER_CONTROLS)) {
                when (row.first()) {
                    HomeCardItemIds.RADIOS -> PcRadioSwitches(
                        pcName = device.name,
                        state = device.deckState,
                        onSet = { wifi, bluetooth -> onSetPcRadio(device.id, wifi, bluetooth) },
                    )
                    HomeCardItemIds.BRIGHTNESS -> PcBrightnessSliders(
                        displays = displays.orEmpty(),
                        onSet = { display, brightness -> onSetPcBrightness(device.id, display, brightness) },
                    )
                    else -> ActionTiles(tiles = row.mapNotNull { tile(it) }, size = size)
                }
            }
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
    val screenLabel = stringResource(R.string.see_screen)

    val tiles = active.mapNotNull { id ->
        when (id) {
            HomeCardItemIds.PEER_SCREEN -> HomeTile(
                id = id,
                label = screenLabel,
                icon = NectarIcons.Pref.Phone,
                // An older app over there: it opens all the same, and says what to update.
                enabled = device.online,
                onClick = { context.startActivity(app.nectarlink.android.ui.phonescreen.PhoneScreenActivity.intent(context, device.id)) },
            )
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
                onClick = { pickFiles.pick(context, ANY_FILE) },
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
                    icon = NectarIcons.Touchpad,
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

/**
 * Clipboard history card body inside [HomeCardFrame] supporting S (one-row strip) and M. Copied
 * text that looks private stays hidden until it's shown. A tap opens the history.
 */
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
    val hidden = remember(latest.id, latest.text) {
        latest.kind == ClipboardItemKind.TEXT && looksSecret(latest.text)
    }
    var revealed by remember(latest.id) { mutableStateOf(false) }
    val preview = when {
        latest.kind == ClipboardItemKind.IMAGE -> stringResource(R.string.clipboard_history_image)
        hidden && !revealed -> stringResource(R.string.clip_hidden)
        else -> latest.text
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
        if (hidden) {
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(
                    onClick = { revealed = !revealed },
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                    modifier = Modifier.heightIn(min = 28.dp),
                ) {
                    Text(
                        stringResource(if (revealed) R.string.clipboard_preview_hide else R.string.clipboard_preview_reveal),
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
            }
        }
    }
}

/**
 * Timeline card body inside [HomeCardFrame] supporting S (one item) and M (recent items). A tap
 * opens the Timeline; on copied text that looks private the first one shows it.
 */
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
    // The gap between two entries belongs to them, so every tap on the card does something.
    val shown = entries.take(if (size == CardSize.S) 1 else 3)
    Column(modifier = Modifier.fillMaxWidth()) {
        shown.forEachIndexed { index, entry ->
            val hidden = remember(entry.id, entry.title, entry.detail) { isSecretEntry(entry) }
            var revealed by remember(entry.id) { mutableStateOf(false) }
            val concealed = hidden && !revealed
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { if (concealed) revealed = true else onOpen() }
                    .padding(top = if (index == 0) 0.dp else 4.dp, bottom = if (index == shown.lastIndex) 0.dp else 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    painter = painterResource(timelineIcon(entry)),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(NectarIconSize.Md),
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = if (concealed) stringResource(R.string.clip_hidden) else entryTitle(entry),
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = listOfNotNull(
                            timelineDirection(entry),
                            if (concealed) stringResource(R.string.clip_hidden_hint) else null,
                        ).joinToString(" · "),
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

@Composable
private fun EmptyRow(text: String, onOpen: () -> Unit) {
    Text(
        text = text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onOpen)
            .padding(vertical = 4.dp),
    )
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
    Column(
        modifier = modifier
            .fillMaxWidth()
            .drawWithCache {
                val strokePx = 1.5.dp.toPx()
                val half = strokePx * 0.5f
                val radius = HOME_CARD_RADIUS.toPx()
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
