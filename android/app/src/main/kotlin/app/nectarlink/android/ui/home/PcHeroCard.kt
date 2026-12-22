// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.WakeState
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.UNAVAILABLE_ALPHA
import app.nectarlink.android.ui.kit.buttonShape
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.mainButtonShadow
import app.nectarlink.android.ui.kit.pressScale
import app.nectarlink.android.ui.kit.tileColor
import app.nectarlink.android.ui.kit.tileRadius
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalHomeCardColors
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.bentoWell

/** The one thing the PC's card offers first. */
internal enum class HeroMain { CONTROL, WAKE, WAKING, RECONNECT }

/**
 * What the PC's card offers first: controlling it while it's there, and waking or reconnecting
 * to it while it isn't. [items] is what its owner ticked for the card: without Control PC there's
 * no main button while it's connected, but the way back to the PC always shows.
 */
internal fun heroMain(device: Device, items: List<String>): HeroMain? = when {
    !device.online && device.wakeState == WakeState.Waking -> HeroMain.WAKING
    !device.online && !device.reconnect -> HeroMain.RECONNECT
    !device.online && device.canWake -> HeroMain.WAKE
    HomeCardItemIds.REMOTE in items -> HeroMain.CONTROL
    else -> null
}

/** The colours of what sits on the PC's card, which can have a colour of its own (Settings, Appearance). */
@Immutable
private class HeroColors(
    val ink: Color,
    val quietInk: Color,
    val main: Color,
    val onMain: Color,
    val button: Color,
    val line: Color?,
    val dot: Color,
)

@Composable
private fun heroColors(online: Boolean): HeroColors {
    val scheme = MaterialTheme.colorScheme
    val custom = LocalHomeCardColors.current
    val ink = LocalContentColor.current
    val graphite = LocalGraphiteTheme.current && custom == null
    val fill = custom?.fillInk ?: ink
    return HeroColors(
        ink = ink,
        quietInk = if (custom?.exact == true) ink else ink.copy(alpha = 0.80f),
        main = custom?.active ?: scheme.primary,
        onMain = custom?.background ?: scheme.onPrimary,
        // Never the tonal colour here: on the card's peach it all but disappears.
        button = if (graphite) tileColor() else fill.copy(alpha = if (LocalGlassTheme.current) 0.14f else 0.10f),
        line = if (graphite) scheme.outlineVariant else null,
        dot = if (online) custom?.active ?: scheme.primary else custom?.inactive ?: scheme.outline,
    )
}

/**
 * The PC's card, first on Home: its name, how it's connected and what you do with it most.
 * The rest (Disconnect, arranging Home) is in its menu.
 * - S: one row with the main action as an icon; the other actions are in the menu.
 * - M: the main action across the card and the others in pairs under it.
 * - L: M and the PC's details.
 */
@Composable
internal fun PcHeroCardBody(
    device: Device,
    size: CardSize,
    items: List<String>,
    ringing: Boolean,
    actions: PcActions,
    onWake: (String) -> Unit,
    onSetReconnect: (String, Boolean) -> Unit,
    onChooseItems: () -> Unit,
    onEnterEdit: () -> Unit,
) {
    val chosen = items.ifEmpty { HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.PC)?.defaultItems.orEmpty() }
    val colors = heroColors(device.online)
    val main = heroMain(device, chosen)
    PcTiles(device = device, ringing = ringing, actions = actions) { tile ->
        val others = chosen.filter { it != HomeCardItemIds.REMOTE }.mapNotNull { tile(it) }
        val mainTile = when (main) {
            HeroMain.CONTROL -> tile(HomeCardItemIds.REMOTE)
            HeroMain.WAKE -> HomeTile(
                id = "wake",
                label = stringResource(R.string.home_wake_pc),
                icon = NectarIcons.Power,
                enabled = true,
                onClick = { onWake(device.id) },
            )
            HeroMain.WAKING -> HomeTile(
                id = "wake",
                label = stringResource(R.string.wake_waking, device.name),
                icon = NectarIcons.Power,
                enabled = false,
                onClick = {},
            )
            HeroMain.RECONNECT -> HomeTile(
                id = "reconnect",
                label = stringResource(R.string.action_reconnect),
                icon = NectarIcons.Refresh,
                enabled = true,
                onClick = { onSetReconnect(device.id, true) },
            )
            null -> null
        }
        val menu: @Composable () -> Unit = {
            HeroMenu(
                device = device,
                ink = colors.ink,
                extra = if (size == CardSize.S) others else emptyList(),
                onSetReconnect = onSetReconnect,
                onChooseItems = onChooseItems,
                onEnterEdit = onEnterEdit,
            )
        }
        Column(Modifier.fillMaxWidth()) {
            if (size == CardSize.S) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Column(Modifier.weight(1f).padding(end = 4.dp)) {
                        HeroName(device, small = true)
                        HeroStatus(device, colors, maxLines = 1)
                    }
                    if (mainTile != null) HeroMainIcon(mainTile, colors)
                    menu()
                }
                if (main == HeroMain.WAKING) WakingBar(colors)
                return@Column
            }
            Row(verticalAlignment = Alignment.Top) {
                Column(Modifier.weight(1f)) {
                    HeroName(device, small = false)
                    if (size == CardSize.L) {
                        device.model?.takeIf { it.isNotBlank() && it != device.name }?.let { model ->
                            Text(
                                model,
                                style = MaterialTheme.typography.bodyMedium,
                                color = colors.quietInk,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    Spacer(Modifier.height(2.dp))
                    HeroStatus(device, colors, maxLines = 2)
                }
                menu()
            }
            if (mainTile != null || others.isNotEmpty()) Spacer(Modifier.height(16.dp))
            if (mainTile != null) {
                HeroMainButton(mainTile, colors)
                if (main == HeroMain.WAKING) WakingBar(colors)
                if (others.isNotEmpty()) Spacer(Modifier.height(8.dp))
            }
            HeroOthers(others, colors)
            if (size == CardSize.L) HeroDetails(device, colors)
            if (!device.online && device.wakeState == WakeState.TimedOut) WakeTimedOut(device, colors)
        }
    }
}

@Composable
private fun HeroName(device: Device, small: Boolean) {
    Text(
        device.name,
        style = if (small) MaterialTheme.typography.titleLarge else MaterialTheme.typography.displaySmall,
        maxLines = if (small) 1 else 2,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.semantics { heading() },
    )
}

/** How the PC is connected and its battery, in one line. A ring instead of a dot says it's away without colour. */
@Composable
private fun HeroStatus(device: Device, colors: HeroColors, maxLines: Int) {
    val link = when {
        !device.online && device.wakeState == WakeState.Waking -> stringResource(R.string.wake_waking, device.name)
        !device.online && !device.reconnect -> stringResource(R.string.link_not_reconnecting)
        !device.online && device.removedByPeer -> stringResource(R.string.link_removed_there, device.name)
        else -> linkText(device.link)
    }
    val battery = device.battery?.takeIf { device.online }?.let {
        stringResource(
            if (it.charging) R.string.home_status_battery_charging else R.string.home_status_battery,
            it.level.toInt(),
        )
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        val online = device.online
        Spacer(
            Modifier.size(8.dp).drawBehind {
                if (online) {
                    drawCircle(colors.dot)
                } else {
                    val stroke = 1.5.dp.toPx()
                    drawCircle(colors.dot, radius = (this.size.minDimension - stroke) / 2, style = Stroke(stroke))
                }
            },
        )
        Spacer(Modifier.width(8.dp))
        Text(
            listOfNotNull(link, battery).joinToString(" · "),
            style = MaterialTheme.typography.bodyMedium,
            color = colors.quietInk,
            maxLines = maxLines,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun HeroMainButton(tile: HomeTile, colors: HeroColors) {
    HeroButton(
        tile = tile,
        colors = colors,
        filled = true,
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .then(if (tile.enabled) Modifier.mainButtonShadow() else Modifier),
    )
}

/** The other actions in pairs; one under the other where large text needs the width. */
@Composable
private fun HeroOthers(tiles: List<HomeTile>, colors: HeroColors) {
    if (tiles.isEmpty()) return
    val columns = if (LocalDensity.current.fontScale >= 1.5f) 1 else 2
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.chunked(columns).forEach { row ->
            Row(
                modifier = Modifier.fillMaxWidth().height(IntrinsicSize.Min),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                row.forEach { tile ->
                    HeroButton(
                        tile = tile,
                        colors = colors,
                        filled = false,
                        modifier = Modifier.weight(1f).heightIn(min = 48.dp).fillMaxHeight(),
                    )
                }
            }
        }
    }
}

@Composable
private fun HeroButton(tile: HomeTile, colors: HeroColors, filled: Boolean, modifier: Modifier) {
    val source = remember { MutableInteractionSource() }
    val content: @Composable RowScope.() -> Unit = {
        Icon(painterResource(tile.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
        Spacer(Modifier.width(8.dp))
        Text(
            tile.label,
            style = MaterialTheme.typography.labelLarge,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
            modifier = Modifier.weight(1f, fill = false),
        )
    }
    androidx.compose.material3.Button(
        onClick = tile.onClick,
        enabled = tile.enabled,
        shape = buttonShape(),
        colors = ButtonDefaults.buttonColors(
            containerColor = if (filled) colors.main else colors.button,
            contentColor = if (filled) colors.onMain else colors.ink,
            disabledContainerColor = Color.Transparent,
            disabledContentColor = colors.ink.copy(alpha = UNAVAILABLE_ALPHA),
        ),
        border = when {
            !tile.enabled -> BorderStroke(1.dp, colors.line ?: colors.ink.copy(alpha = 0.25f))
            filled || colors.line == null -> null
            else -> BorderStroke(1.dp, colors.line)
        },
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
        interactionSource = source,
        content = content,
        modifier = modifier.pressScale(source),
    )
}

@Composable
private fun HeroMainIcon(tile: HomeTile, colors: HeroColors) {
    FilledIconButton(
        onClick = tile.onClick,
        enabled = tile.enabled,
        shape = buttonShape(),
        colors = IconButtonDefaults.filledIconButtonColors(
            containerColor = colors.main,
            contentColor = colors.onMain,
            disabledContainerColor = Color.Transparent,
            disabledContentColor = colors.ink.copy(alpha = UNAVAILABLE_ALPHA),
        ),
        modifier = Modifier.size(48.dp),
    ) {
        Icon(painterResource(tile.icon), contentDescription = tile.label, modifier = Modifier.size(NectarIconSize.Md))
    }
}

/** The card's menu: the connection, what the card shows, and arranging Home. */
@Composable
private fun HeroMenu(
    device: Device,
    ink: Color,
    extra: List<HomeTile>,
    onSetReconnect: (String, Boolean) -> Unit,
    onChooseItems: () -> Unit,
    onEnterEdit: () -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    // Its dots end on the card's inset edge, where the other cards' chevrons do.
    Box(Modifier.offset(x = 14.dp)) {
        IconButton(onClick = { open = true }, modifier = Modifier.size(48.dp)) {
            Icon(
                painterResource(NectarIcons.MoreVertical),
                contentDescription = stringResource(R.string.home_pc_options, device.name),
                tint = ink,
                modifier = Modifier.size(NectarIconSize.Md),
            )
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
            extra.forEach { tile ->
                MenuRow(tile.label, tile.icon, enabled = tile.enabled) {
                    open = false
                    tile.onClick()
                }
            }
            if (extra.isNotEmpty()) HorizontalDivider()
            if (device.reconnect) {
                MenuRow(
                    stringResource(if (device.online) R.string.action_disconnect else R.string.action_stop_reconnecting),
                    NectarIcons.Close,
                ) {
                    open = false
                    onSetReconnect(device.id, false)
                }
            } else {
                MenuRow(stringResource(R.string.action_reconnect), NectarIcons.Refresh) {
                    open = false
                    onSetReconnect(device.id, true)
                }
            }
            MenuRow(stringResource(R.string.home_choose_items), NectarIcons.Tune) {
                open = false
                onChooseItems()
            }
            MenuRow(stringResource(R.string.home_edit), NectarIcons.Edit) {
                open = false
                onEnterEdit()
            }
        }
    }
}

@Composable
internal fun MenuRow(label: String, icon: Int, enabled: Boolean = true, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(label) },
        leadingIcon = { Icon(painterResource(icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md)) },
        enabled = enabled,
        onClick = onClick,
    )
}

@Composable
private fun WakingBar(colors: HeroColors) {
    // With reduced motion the button's words say it, and nothing pretends to know how far it is.
    if (LocalReducedMotion.current) return
    LinearProgressIndicator(
        color = colors.main,
        trackColor = colors.button,
        modifier = Modifier.fillMaxWidth().padding(top = 10.dp),
    )
}

@Composable
private fun HeroDetails(device: Device, colors: HeroColors) {
    val os = when (device.os.lowercase()) {
        "windows" -> "Windows"
        "macos", "darwin" -> "macOS"
        "linux" -> "Linux"
        else -> device.os.ifBlank { stringResource(R.string.home_card_pc) }
    }
    val battery = device.battery?.let {
        stringResource(if (it.charging) R.string.battery_charging else R.string.battery_level, it.level.toInt())
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 12.dp)
            .bentoWell(cornerRadius = tileRadius(), fillColor = colors.button, borderColor = colors.line ?: Color.Transparent)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        HeroDetail(stringResource(R.string.home_pc_detail_system), os, colors, Modifier.weight(1f))
        HeroDetail(stringResource(R.string.home_pc_detail_connection), linkText(device.link), colors, Modifier.weight(1f))
        if (battery != null) {
            HeroDetail(stringResource(R.string.home_pc_detail_battery), battery, colors, Modifier.weight(1f))
        }
    }
}

@Composable
private fun HeroDetail(label: String, value: String, colors: HeroColors, modifier: Modifier) {
    Column(modifier.semantics(mergeDescendants = true) {}, verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(label, style = MaterialTheme.typography.labelSmall, color = colors.quietInk)
        Text(value, style = MaterialTheme.typography.labelLarge, color = colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun WakeTimedOut(device: Device, colors: HeroColors) {
    Column(
        Modifier
            .fillMaxWidth()
            .padding(top = 12.dp)
            .bentoWell(cornerRadius = tileRadius(), fillColor = colors.button, borderColor = colors.line ?: Color.Transparent)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            stringResource(R.string.wake_not_connected_title, device.name),
            style = MaterialTheme.typography.titleSmall,
            color = colors.ink,
        )
        // Nothing on the PC answers before the first sign-in, so this can only be a "may" (#1291).
        Text(
            stringResource(R.string.wake_sign_in_text),
            style = MaterialTheme.typography.bodySmall,
            color = colors.ink,
        )
        Text(
            stringResource(R.string.wake_timeout_text, device.name),
            style = MaterialTheme.typography.bodySmall,
            color = colors.ink,
        )
    }
}
