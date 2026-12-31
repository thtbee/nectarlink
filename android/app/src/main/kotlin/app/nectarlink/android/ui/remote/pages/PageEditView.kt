// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.kit.tileColor
import app.nectarlink.android.ui.theme.LocalGraphiteTheme

/** A page while it's edited, where it is: its buttons with dashed edges, its pad, and the bar under the thumb. */
@Composable
internal fun PageEditView(page: ControlPage, stage: PageStage, state: PagesState, modifier: Modifier = Modifier) {
    val names = rememberActNames(stage)
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    fun runsOf(row: ButtonRow) = if (mirrored && row.mirrors(page.surface)) Runs.LEFT else Runs.RIGHT
    val chosen = state.selected?.let { page.rows.spotOf(it) }
    Box(modifier) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val beside = PageLayout.besideWhileEditing(page, maxWidth.value.toInt(), (maxHeight - EDIT_BAR).value.toInt())
            val besideWidth = minOf(BESIDE_WIDTH, maxWidth / 2)
            // The bar is always there; the buttons scroll when they and the least of a pad don't fit.
            val room = maxHeight - EDIT_BAR - if (beside) 0.dp else EDIT_PAD + 10.dp
            val rows: @Composable () -> Unit = { EditRows(page, stage, state, names, ::runsOf, Modifier.heightIn(max = room)) }
            val bar: @Composable () -> Unit = {
                EditBar(state, page, Board.ROWS, names, chosen?.let { runsOf(page.rows[it.row]) } ?: Runs.RIGHT, Modifier.padding(top = 10.dp))
            }
            if (beside) {
                Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    EditPad(page.surface, state, Modifier.weight(1f).fillMaxHeight())
                    Column(Modifier.width(besideWidth).fillMaxHeight(), verticalArrangement = Arrangement.Bottom) {
                        rows()
                        bar()
                    }
                }
            } else {
                Column(Modifier.fillMaxSize()) {
                    if (page.pad.below) {
                        rows()
                        Spacer(Modifier.height(10.dp))
                    }
                    EditPad(page.surface, state, Modifier.weight(1f).fillMaxWidth())
                    if (!page.pad.below) {
                        Spacer(Modifier.height(10.dp))
                        rows()
                    }
                    bar()
                }
            }
        }
        if (state.sheet == null) EditNoticeBar(state, Modifier.align(Alignment.BottomCenter).padding(bottom = EDIT_BAR + 4.dp))
    }
}

/** The rows of [page] with all their buttons, also the ones that wait for the keyboard. */
@Composable
private fun EditRows(
    page: ControlPage,
    stage: PageStage,
    state: PagesState,
    names: ActNames,
    runsOf: (ButtonRow) -> Runs,
    modifier: Modifier,
) {
    val faces = ButtonFaces(LocalResources.current, names, stage.pc, stage.pages)
    val square = LocalGraphiteTheme.current
    val drag = remember(page.id) { BoardDrag { id, spot -> state.drop(page.id, Board.ROWS, id, spot.target, spot.after) } }
    val scroll = rememberScrollState()
    Column(modifier.verticalScroll(scroll)) {
        page.rows.forEachIndexed { index, row ->
            if (row.withKeyboard && page.rows.getOrNull(index - 1)?.withKeyboard != true) {
                Text(
                    stringResource(R.string.pages_with_keyboard),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 4.dp),
                )
            }
            PageRow(row, page.surface) { button, size ->
                key(button.id) {
                    val face = faces.of(button, emptySet(), emptySet(), asItCame = false).copy(on = null)
                    val key = face.look == ButtonLook.KEY
                    EditButton(
                        id = button.id,
                        face = face,
                        selected = state.selected == button.id,
                        colors = editColors(face),
                        shape = if (key) MaterialTheme.shapes.small else MaterialTheme.shapes.large,
                        corner = if (square) 3.dp else if (key) 12.dp else 20.dp,
                        drag = drag,
                        runs = runsOf(row),
                        longPress = scroll.maxValue > 0,
                        onSelect = {
                            state.notice = null
                            state.selected = if (state.selected == button.id) null else button.id
                        },
                        modifier = size,
                    )
                }
            }
            page.rows.getOrNull(index + 1)?.let { next -> Spacer(Modifier.height(gapAfter(row, next).dp)) }
        }
    }
}

@Composable
private fun editColors(face: ButtonFace): EditColors {
    val scheme = MaterialTheme.colorScheme
    return EditColors(
        fill = when {
            face.faint -> Color.Transparent
            face.look == ButtonLook.PRIMARY -> scheme.primary
            face.look == ButtonLook.TONAL -> tileColor()
            face.look == ButtonLook.OUTLINED -> Color.Transparent
            else -> scheme.surface
        },
        content = if (face.look == ButtonLook.PRIMARY && !face.faint) scheme.onPrimary else scheme.onSurface,
        edge = scheme.outline,
        selected = scheme.primary,
    )
}

/** Where the pad is, while editing: what to do here, and the way to its own settings. */
@Composable
internal fun EditPad(surface: Surface, state: PagesState, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier
            .heightIn(min = 48.dp)
            .drawBehind {
                val width = 1.5.dp.toPx()
                drawRoundRect(scheme.surfaceContainerHigh, cornerRadius = CornerRadius(20.dp.toPx()))
                drawRoundRect(
                    scheme.outline,
                    topLeft = Offset(width / 2, width / 2),
                    size = Size(size.width - width, size.height - width),
                    cornerRadius = CornerRadius(20.dp.toPx()),
                    style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(5.dp.toPx(), 4.dp.toPx()))),
                )
            }
            .padding(horizontal = 16.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            stringResource(R.string.pages_edit_hint),
            style = MaterialTheme.typography.bodySmall,
            color = scheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            maxLines = 2,
            modifier = Modifier.weight(1f, fill = false),
        )
        TextButton(onClick = { state.sheet = EditSheet.Pad }, modifier = Modifier.heightIn(min = 48.dp)) {
            Text(stringResource(padTitle(surface)), textAlign = TextAlign.Center)
        }
    }
}

/** What the pad's own settings are called on a page with [surface]. */
internal fun padTitle(surface: Surface): Int = when (surface) {
    Surface.TOUCHPAD -> R.string.pages_pad_touchpad
    Surface.AIR_MOUSE -> R.string.pages_pad_air
    Surface.LASER -> R.string.pages_pad_laser
    Surface.SCREEN -> R.string.pages_pad_screen
    Surface.NONE -> R.string.pages_pad_none
}

/** The bar with the gap over it. */
private val EDIT_BAR = 58.dp

/** The least height the pad has while editing. */
private val EDIT_PAD = 96.dp
