// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.deck.deckTileIcon
import app.nectarlink.android.ui.deck.deckTileLabel
import app.nectarlink.android.ui.deck.opensTouchpad
import app.nectarlink.android.ui.home.GalleryEditorRow
import app.nectarlink.android.ui.home.GalleryOrderRow
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.kit.segmentShape
import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor
import app.nectarlink.android.ui.theme.nectarSwitchColors
import app.nectarlink.core.DeckTile

private enum class Panel(@StringRes val title: Int) {
    Normal(R.string.screen_controls_actions),
    Left(R.string.screen_controls_left),
    Right(R.string.screen_controls_right),
}

private fun ScreenControls.actions(panel: Panel) = when (panel) {
    Panel.Normal -> normal.actions
    Panel.Left -> fullscreen.leftActions
    Panel.Right -> fullscreen.rightActions
}

private fun ScreenControls.withActions(panel: Panel, actions: List<ScreenAction>) = when (panel) {
    Panel.Normal -> copy(normal = normal.copy(actions = actions))
    Panel.Left -> copy(fullscreen = fullscreen.copy(leftActions = actions))
    Panel.Right -> copy(fullscreen = fullscreen.copy(rightActions = actions))
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ScreenControlsSheet(
    device: Device,
    controls: ScreenControls,
    onChange: (ScreenControls) -> Unit,
    onDismiss: () -> Unit,
) {
    var fullscreen by rememberSaveable(device.id) { mutableStateOf(false) }
    var addingTo by rememberSaveable(device.id) { mutableStateOf<Panel?>(null) }
    val target = addingTo
    val tiles = remember(device.deckLayout) {
        device.deckLayout?.pages.orEmpty().flatMap { it.tiles }.associateBy { it.id }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = glassModalScrimColor(),
    ) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 18.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(
                        stringResource(if (target == null) R.string.screen_controls_edit else R.string.screen_controls_add),
                        style = MaterialTheme.typography.titleLarge,
                    )
                    Text(
                        device.name,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                TextButton(onClick = { if (target == null) onDismiss() else addingTo = null }) {
                    Text(stringResource(R.string.action_done))
                }
            }
            if (target == null) {
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    SegmentedButton(
                        selected = !fullscreen,
                        onClick = { fullscreen = false },
                        shape = segmentShape(0, 2),
                    ) { Text(stringResource(R.string.screen_controls_normal)) }
                    SegmentedButton(
                        selected = fullscreen,
                        onClick = { fullscreen = true },
                        shape = segmentShape(1, 2),
                    ) { Text(stringResource(R.string.pc_mirror_fullscreen)) }
                }
            }

            key(target, fullscreen) {
                LazyColumn(
                    Modifier.fillMaxWidth().heightIn(max = 520.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (target != null) {
                        val used = if (target == Panel.Normal) controls.normal.actions
                            else controls.fullscreen.leftActions + controls.fullscreen.rightActions
                        val builtins = Builtin.entries.filter {
                            it !in used && (target != Panel.Normal || (it != Builtin.Mode && it != Builtin.LeftClick))
                        }
                        item { ControlsHeading(stringResource(R.string.screen_controls_builtin)) }
                        items(builtins, key = { it.key }) { action ->
                            AddControl(action, tile = null) {
                                onChange(controls.withActions(target, controls.actions(target) + action))
                            }
                        }
                        item { ControlsHeading(stringResource(R.string.action_deck_pc)) }
                        val availableTiles = tiles.values.filter { ScreenAction.Deck(it.id) !in used && !opensTouchpad(it) }
                        if (tiles.isEmpty()) {
                            item { Text(stringResource(R.string.deck_hint, device.name)) }
                        } else if (availableTiles.any { isNumberedDeckTileId(it.id) }) {
                            item { Text(stringResource(R.string.screen_controls_update_deck)) }
                        }
                        items(availableTiles, key = { "deck:${it.id}" }) { tile ->
                            val action = ScreenAction.Deck(tile.id)
                            AddControl(action, tile, enabled = !isNumberedDeckTileId(tile.id)) {
                                onChange(controls.withActions(target, controls.actions(target) + action))
                            }
                        }
                    } else {
                        val panels = if (fullscreen) listOf(Panel.Left, Panel.Right) else listOf(Panel.Normal)
                        for (panel in panels) {
                            val actions = controls.actions(panel)
                            val other = when (panel) {
                                Panel.Normal -> null
                                Panel.Left -> Panel.Right
                                Panel.Right -> Panel.Left
                            }
                            item(key = "title_$panel") { ControlsHeading(stringResource(panel.title)) }
                            itemsIndexed(actions, key = { _, action -> action.key }) { index, action ->
                                val tile = (action as? ScreenAction.Deck)?.let { tiles[it.id] }
                                fun move(to: Int) {
                                    val reordered = actions.toMutableList()
                                    reordered.add(to, reordered.removeAt(index))
                                    onChange(controls.withActions(panel, reordered))
                                }
                                GalleryOrderRow(
                                    title = controlTitle(action, tile),
                                    subtitle = controlSubtitle(action),
                                    icon = controlIcon(action, tile),
                                    onMoveUp = if (index > 0) ({ move(index - 1) }) else null,
                                    onMoveDown = if (index < actions.lastIndex) ({ move(index + 1) }) else null,
                                    onHide = { onChange(controls.withActions(panel, actions - action)) },
                                ) {
                                    if (other != null) {
                                        val left = other == Panel.Left
                                        IconButton(
                                            onClick = {
                                                onChange(controls.withActions(panel, actions - action)
                                                    .withActions(other, controls.actions(other) + action))
                                            },
                                            modifier = Modifier.size(48.dp),
                                        ) {
                                            Icon(
                                                painterResource(if (left) NectarIcons.ArrowLeft else NectarIcons.ArrowRight),
                                                stringResource(
                                                    if (left) R.string.screen_controls_move_left else R.string.screen_controls_move_right,
                                                ),
                                                modifier = Modifier.size(NectarIconSize.Sm),
                                            )
                                        }
                                    }
                                }
                            }
                            item(key = "add_$panel") {
                                TextButton(onClick = { addingTo = panel }) {
                                    Text(stringResource(R.string.screen_controls_add))
                                }
                            }
                        }
                        if (!fullscreen) item(key = "touchpad") {
                            val visible = controls.normal.touchpadVisible
                            Row(
                                Modifier.fillMaxWidth()
                                    .toggleable(visible, role = Role.Switch, onValueChange = {
                                        onChange(controls.copy(normal = controls.normal.copy(touchpadVisible = it)))
                                    })
                                    .padding(horizontal = 8.dp, vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(stringResource(R.string.screen_controls_touchpad), Modifier.weight(1f))
                                Switch(visible, onCheckedChange = null, colors = nectarSwitchColors())
                            }
                        }
                        item(key = "reset") {
                            TextButton(
                                onClick = { onChange(ScreenControls.Default) },
                                enabled = controls != ScreenControls.Default,
                            ) { Text(stringResource(R.string.screen_controls_reset)) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ControlsHeading(title: String) {
    Text(title, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun AddControl(action: ScreenAction, tile: DeckTile?, enabled: Boolean = true, onAdd: () -> Unit) {
    GalleryEditorRow(controlTitle(action, tile), controlSubtitle(action), controlIcon(action, tile)) {
        TextButton(onClick = onAdd, enabled = enabled) { Text(stringResource(R.string.home_add)) }
    }
}

@Composable
private fun controlTitle(action: ScreenAction, tile: DeckTile?): String = when {
    action is Builtin -> stringResource(action.title)
    tile == null -> stringResource(R.string.screen_controls_missing_tile)
    else -> deckTileLabel(tile)
}

@Composable
private fun controlSubtitle(action: ScreenAction): String =
    stringResource(if (action is Builtin) R.string.screen_controls_builtin else R.string.action_deck_pc)

private fun controlIcon(action: ScreenAction, tile: DeckTile?): Int = when {
    action is Builtin -> action.icon
    tile == null -> NectarIcons.Bolt
    else -> deckTileIcon(tile)
}
