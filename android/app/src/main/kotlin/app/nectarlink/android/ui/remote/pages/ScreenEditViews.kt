// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.kit.TextButton

/** Editing the buttons of the PC's screen where they are: the bar under the picture, or both sides in full screen. */
@Stable
internal class ScreenEditing(val state: PagesState, val page: ControlPage, val names: ActNames, private val faces: ButtonFaces, val board: Board) {
    val drag = BoardDrag { id, spot -> state.drop(page.id, board, id, spot.target, spot.after) }

    fun face(button: PageButton): ButtonFace = faces.of(button, emptySet(), emptySet(), asItCame = false).copy(on = null)
}

@Composable
internal fun rememberScreenEditing(state: PagesState, page: ControlPage, stage: PageStage, fullScreen: Boolean): ScreenEditing {
    val names = rememberActNames(stage)
    val resources = LocalResources.current
    val board = if (fullScreen) Board.SIDES else Board.BAR
    return remember(state, page, names, board) { ScreenEditing(state, page, names, ButtonFaces(resources, names, stage.pc, stage.pages), board) }
}

/** One button of the bar or a side while editing, with its icon where it shows one. */
@Composable
private fun ScreenEditButton(editing: ScreenEditing, button: PageButton, runs: Runs, dark: Boolean, scrolls: Boolean, iconOnly: Boolean, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val state = editing.state
    val face = editing.face(button)
    // The stream quality shows its words, as it does outside of editing.
    val icon = face.icon != 0 && button.name == null && button.act != Act.Named("quality")
    EditButton(
        id = button.id,
        face = face,
        selected = state.selected == button.id,
        colors = EditColors(
            fill = if (dark) Color.White.copy(alpha = 0.10f) else scheme.surfaceContainerHigh,
            content = if (dark) Color.White else scheme.onSurface,
            edge = if (dark) Color.White.copy(alpha = 0.6f) else scheme.outline,
            selected = if (dark) Color.White else scheme.primary,
        ),
        shape = RoundedCornerShape(12.dp),
        corner = 12.dp,
        drag = editing.drag,
        runs = runs,
        longPress = scrolls,
        onSelect = {
            state.notice = null
            state.selected = if (state.selected == button.id) null else button.id
        },
        modifier = modifier,
    ) {
        if (icon && iconOnly) {
            Icon(painterResource(face.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
        } else {
            KeyLabel(face.label)
        }
    }
}

/** [row] as a bar that wraps, as it does outside of editing, with [last] after it. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun EditedBar(editing: ScreenEditing, row: ButtonRow, dark: Boolean, modifier: Modifier = Modifier, last: @Composable () -> Unit = {}) {
    FlowRow(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.Absolute.spacedBy(4.dp, Alignment.CenterHorizontally),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (button in row.buttons) key(button.id) {
            ScreenEditButton(editing, button, Runs.RIGHT, dark, scrolls = false, iconOnly = true, modifier = Modifier.widthIn(min = 48.dp, max = 132.dp).height(48.dp))
        }
        last()
    }
}

/** Both sides one after the other, where there's no room for them beside the picture. */
@Composable
internal fun EditedSides(editing: ScreenEditing, modifier: Modifier = Modifier) {
    val screen = editing.page.screen ?: return
    Column(modifier.heightIn(max = 280.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for ((name, row) in listOf(R.string.pages_side_left to screen.left, R.string.pages_side_right to screen.right)) {
            Text(stringResource(name), style = MaterialTheme.typography.labelMedium, color = Color.White, modifier = Modifier.semantics { heading() })
            EditedBar(editing, row, dark = true)
        }
    }
}

/** The buttons of one side, under each other, each [height] high. */
@Composable
internal fun ColumnScope.EditedSide(editing: ScreenEditing, row: ButtonRow, height: Dp, iconOnly: Boolean) {
    for (button in row.buttons) key(button.id) {
        ScreenEditButton(editing, button, Runs.DOWN, dark = true, scrolls = false, iconOnly = iconOnly, modifier = Modifier.fillMaxWidth().height(maxOf(height, 48.dp)))
    }
}

/** Undo, Done and the bar under the thumb, over the picture in full screen. */
@Composable
internal fun FullScreenEditCard(editing: ScreenEditing, runs: Runs, modifier: Modifier = Modifier) {
    val state = editing.state
    Column(modifier.widthIn(max = 400.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (state.sheet == null) EditNoticeBar(state)
        Column(
            Modifier.clip(MaterialTheme.shapes.medium).background(MaterialTheme.colorScheme.surfaceContainerHigh).padding(8.dp),
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                UndoButton(state)
                Text(
                    stringResource(R.string.pages_edit),
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.weight(1f).padding(horizontal = 4.dp).semantics { heading() },
                )
                TextButton(onClick = state::done, modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.action_done)) }
            }
            EditBar(state, editing.page, editing.board, editing.names, runs)
        }
    }
}
