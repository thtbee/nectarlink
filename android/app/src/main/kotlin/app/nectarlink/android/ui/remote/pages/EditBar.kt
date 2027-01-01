// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedIconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.home.ButtonLabel
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.rememberControlsTimeout
import kotlinx.coroutines.delay

/** In place of Control PC's header while its pages are edited. */
@Composable
internal fun EditHeader(state: PagesState, modifier: Modifier = Modifier) {
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        UndoButton(state)
        Text(
            stringResource(R.string.pages_edit),
            style = MaterialTheme.typography.titleMedium,
            maxLines = 2,
            modifier = Modifier.weight(1f).padding(horizontal = 4.dp).semantics { heading() },
        )
        IconButton(onClick = { state.sheet = EditSheet.More }) {
            Icon(painterResource(NectarIcons.MoreVertical), contentDescription = stringResource(R.string.remote_more_controls))
        }
        Button(onClick = state::done, modifier = Modifier.heightIn(min = 48.dp)) { ButtonLabel(stringResource(R.string.action_done)) }
    }
}

@Composable
internal fun UndoButton(state: PagesState) {
    IconButton(onClick = state::undo, enabled = state.canUndo) {
        Icon(painterResource(NectarIcons.Undo), contentDescription = stringResource(R.string.home_undo))
    }
}

/**
 * Under the thumb while editing: Add a button, or what to do with the selected one. Everything a drag
 * does is here too. [runs]: which way its row goes.
 */
@Composable
internal fun EditBar(state: PagesState, page: ControlPage, board: Board, names: ActNames, runs: Runs, modifier: Modifier = Modifier) {
    val button = state.selected?.let { BoardEdits.button(page, board, it) }
    if (button == null) {
        Button(onClick = { state.sheet = EditSheet.Pick(PickInto.NewButton) }, modifier = modifier.fillMaxWidth().heightIn(min = 48.dp)) {
            Icon(painterResource(NectarIcons.Add), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
            Spacer(Modifier.width(8.dp))
            ButtonLabel(stringResource(R.string.pages_add_button))
        }
        return
    }
    val (back, on) = when (runs) {
        Runs.RIGHT -> NectarIcons.ArrowLeft to NectarIcons.ArrowRight
        Runs.LEFT -> NectarIcons.ArrowRight to NectarIcons.ArrowLeft
        Runs.DOWN -> NectarIcons.ArrowUp to NectarIcons.ArrowDown
    }
    // Earlier is on the side the buttons before it are.
    Row(
        modifier.fillMaxWidth(),
        horizontalArrangement = if (runs == Runs.LEFT) Arrangement.spacedBy(6.dp) else Arrangement.Absolute.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StepButton(back, R.string.pages_earlier, state.canStep(page.id, board, button.id, later = false)) {
            state.step(page.id, board, button.id, later = false)
        }
        StepButton(on, R.string.pages_later, state.canStep(page.id, board, button.id, later = true)) {
            state.step(page.id, board, button.id, later = true)
        }
        FilledTonalButton(onClick = { state.sheet = EditSheet.Change }, contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.weight(1f).heightIn(min = 48.dp)) {
            ButtonLabel(stringResource(R.string.pages_change))
        }
        FilledTonalButton(
            onClick = { state.remove(page.id, board, button.id, names.onButton(button)) },
            contentPadding = PaddingValues(horizontal = 6.dp),
            modifier = Modifier.weight(1f).heightIn(min = 48.dp),
        ) { ButtonLabel(stringResource(R.string.timeline_action_remove)) }
    }
}

@Composable
private fun StepButton(icon: Int, name: Int, enabled: Boolean, onClick: () -> Unit) {
    OutlinedIconButton(
        onClick = onClick,
        enabled = enabled,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier.size(48.dp),
    ) { Icon(painterResource(icon), contentDescription = stringResource(name), modifier = Modifier.size(NectarIconSize.Md)) }
}

/** What was done, with Undo, for a moment. */
@Composable
internal fun EditNoticeBar(state: PagesState, modifier: Modifier = Modifier) {
    val notice = state.notice ?: return
    // Longer for those who asked Android for more time to read, and until the next one with TalkBack.
    val time = rememberControlsTimeout(NOTICE_MS)
    LaunchedEffect(notice) {
        delay(time ?: return@LaunchedEffect)
        state.notice = null
    }
    Surface(
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.inverseSurface,
        contentColor = MaterialTheme.colorScheme.inverseOnSurface,
        shadowElevation = 3.dp,
        modifier = modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Row(Modifier.heightIn(min = 48.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (notice.name != null) stringResource(notice.text, notice.name) else stringResource(notice.text),
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f).padding(vertical = 8.dp),
            )
            if (notice.undo) {
                TextButton(
                    onClick = state::undo,
                    colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.inversePrimary),
                ) { Text(stringResource(R.string.home_undo)) }
            }
        }
    }
}

private const val NOTICE_MS = 5_000L
