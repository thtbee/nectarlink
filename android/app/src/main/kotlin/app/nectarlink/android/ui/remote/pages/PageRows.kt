// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.remote.WRAP_FROM_SCALE

/** The gap under a row, in dp, before [next]: rows of keys sit closer. */
internal fun gapAfter(row: ButtonRow, next: ButtonRow): Int = if (row.isKeys && next.isKeys) 6 else 10

/**
 * One row of buttons, each drawn by [button] with its share of the width. They run left to right in every
 * language, like the mouse's own buttons, but for the slides and the keys for the keyboard ([mirrors]).
 * Large text puts more than [wrapAt] words on a line of their own. [last] comes after them.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PageRow(
    row: ButtonRow,
    surface: Surface,
    /** The row is as high as it's told, not as its size says. */
    fills: Boolean = false,
    last: (@Composable RowScope.() -> Unit)? = null,
    button: @Composable (PageButton, Modifier) -> Unit,
) {
    val gap = if (surface == Surface.TOUCHPAD || surface == Surface.NONE || row.isKeys) 6.dp else 8.dp
    val arrangement = if (row.mirrors(surface)) Arrangement.spacedBy(gap) else Arrangement.Absolute.spacedBy(gap)
    val height = if (fills) Modifier.fillMaxHeight() else Modifier.height(row.size.height.dp)
    val content: @Composable RowScope.() -> Unit = {
        for (it in row.buttons) key(it.id) {
            // Two share the row evenly; more of them get what their words need.
            val share = if (it.name == null && row.buttons.size > 2) Actions.of(it.act)?.fit ?: 1f else 1f
            button(it, Modifier.weight(share * it.width).then(height))
        }
        last?.invoke(this)
    }
    // Words side by side: with large text they need a second line.
    val words = !fills && row.size.height <= RowSize.NORMAL.height && row.buttons.size > 2 && row.buttons.all { lookOf(it) != ButtonLook.KEY }
    if (words) {
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = arrangement,
            verticalArrangement = Arrangement.spacedBy(gap),
            maxItemsInEachRow = when {
                LocalDensity.current.fontScale < WRAP_FROM_SCALE -> Int.MAX_VALUE
                surface == Surface.LASER -> 2
                else -> 3
            },
        ) { content() }
    } else {
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = arrangement) { content() }
    }
}

/** Whether the row runs the other way in a language that's read from the right. */
internal fun ButtonRow.mirrors(surface: Surface): Boolean = surface == Surface.LASER || withKeyboard

/** [rows] under each other. */
@Composable
internal fun PageRows(rows: List<ButtonRow>, modifier: Modifier = Modifier, row: @Composable (Int, ButtonRow) -> Unit) {
    Column(modifier) {
        rows.forEachIndexed { index, it ->
            row(index, it)
            rows.getOrNull(index + 1)?.let { next -> Spacer(Modifier.height(gapAfter(it, next).dp)) }
        }
    }
}
