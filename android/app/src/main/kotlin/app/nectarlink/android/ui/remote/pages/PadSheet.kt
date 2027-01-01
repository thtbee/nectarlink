// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.TextButton
import kotlin.math.roundToInt

/** How the pad of [page] works, what its gestures and the volume buttons do, and the vibration. */
@Composable
internal fun ColumnScope.PadSheet(state: PagesState, page: ControlPage, names: ActNames, pc: PcAbilities) {
    fun pad(change: (PadOptions) -> PadOptions) = state.changePage(page.id) { it.copy(pad = change(it.pad)) }
    val pad = page.pad
    val moves = page.surface == Surface.TOUCHPAD || page.surface == Surface.AIR_MOUSE
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        if (page.surface == Surface.TOUCHPAD) {
            SheetLabel(R.string.pages_moves)
            SheetChoices {
                SheetChoice(stringResource(R.string.pages_moves_pointer), pad.moves == Moves.POINTER) { pad { it.copy(moves = Moves.POINTER) } }
                SheetChoice(stringResource(R.string.pages_moves_page), pad.moves == Moves.PAGE) { pad { it.copy(moves = Moves.PAGE) } }
                SheetChoice(stringResource(R.string.pages_moves_arrows), pad.moves == Moves.ARROWS) { pad { it.copy(moves = Moves.ARROWS) } }
            }
        }
        if (moves) {
            SpeedSlider(pad.speed) { speed -> pad { it.copy(speed = speed) } }
            // The strip is saved by the side it's on in a language read from the left.
            val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
            val (left, right) = if (mirrored) Strip.RIGHT to Strip.LEFT else Strip.LEFT to Strip.RIGHT
            SheetLabel(R.string.pages_strip)
            SheetChoices {
                SheetChoice(stringResource(R.string.pages_strip_left), pad.strip == left) { pad { it.copy(strip = left) } }
                SheetChoice(stringResource(R.string.pages_strip_right), pad.strip == right) { pad { it.copy(strip = right) } }
                SheetChoice(stringResource(R.string.pages_hidden), pad.strip == Strip.HIDDEN) { pad { it.copy(strip = Strip.HIDDEN) } }
            }
            if (pad.strip != Strip.HIDDEN) {
                SheetSwitch(stringResource(R.string.pages_strip_flipped), pad.stripFlipped) { on -> pad { it.copy(stripFlipped = on) } }
            }
        }
        if (page.surface == Surface.TOUCHPAD) {
            SheetSwitch(stringResource(R.string.pages_zoom_buttons), pad.zoomButtons) { on -> pad { it.copy(zoomButtons = on) } }
        }
        page.screen?.let { screen ->
            SheetSwitch(stringResource(R.string.screen_controls_touchpad), screen.touchpad) { on ->
                state.changePage(page.id) { it.copy(screen = it.screen?.copy(touchpad = on)) }
            }
        }
        if (page.surface != Surface.NONE && page.surface != Surface.SCREEN) {
            SheetLabel(R.string.pages_where)
            SheetChoices {
                SheetChoice(stringResource(R.string.pages_above), !pad.below) { pad { it.copy(below = false) } }
                SheetChoice(stringResource(R.string.pages_below), pad.below) { pad { it.copy(below = true) } }
            }
        }
        val gestures = PadGesture.of(page.surface)
        if (gestures.isNotEmpty()) {
            SheetLabel(R.string.pages_gestures)
            for (gesture in gestures) {
                val act = page.does(gesture)
                // A gesture an older PC or a Mac has no word for does nothing there, and says why.
                val lack = pc.lacks(act, state.pages, fromPad = true)
                SheetRow(
                    stringResource(gesture.title),
                    listOfNotNull(names.title(act), lack?.let(names::why)).joinToString(". "),
                    faint = lack != null,
                    onClick = { state.sheet = EditSheet.Pick(PickInto.Gesture(gesture)) },
                ) { TurnOn(act) { state.changePage(page.id) { it.with(gesture, act.turned(off = false)) } } }
            }
            if (page.surface == Surface.TOUCHPAD) {
                SheetNote(stringResource(R.string.pages_gestures_note))
                if (state.pages.pages.any { it.id != page.id && PageListEdits.sharesGestures(page, it) }) {
                    SheetRow(stringResource(R.string.pages_gestures_copy), icon = NectarIcons.Copy, onClick = {
                        state.change(EditNotice(R.string.pages_gestures_copied, undo = true)) { PageListEdits.copyGestures(it, page.id) }
                    })
                }
            }
        }
        SheetLabel(R.string.pages_volume_buttons)
        VolumeRow(R.string.deck_default_volume_up, page.volume.up, state, names, up = true) { act ->
            state.changePage(page.id) { it.copy(volume = it.volume.copy(up = act)) }
        }
        VolumeRow(R.string.deck_default_volume_down, page.volume.down, state, names, up = false) { act ->
            state.changePage(page.id) { it.copy(volume = it.volume.copy(down = act)) }
        }
        SheetLabel(R.string.pages_buzz)
        SheetChoices {
            for ((buzz, name) in BUZZES) SheetChoice(stringResource(name), page.buzz == buzz) { state.changePage(page.id) { it.copy(buzz = buzz) } }
        }
    }
}

private val BUZZES = listOf(Buzz.OFF to R.string.settings_state_off, Buzz.LIGHT to R.string.pages_buzz_light, Buzz.STRONG to R.string.pages_buzz_strong)

@Composable
private fun VolumeRow(title: Int, act: Act?, state: PagesState, names: ActNames, up: Boolean, onChange: (Act) -> Unit) {
    SheetRow(
        stringResource(title),
        act?.let(names::title) ?: stringResource(R.string.pages_volume_own),
        onClick = { state.sheet = EditSheet.Pick(PickInto.Volume(up)) },
    ) { if (act != null) TurnOn(act) { onChange(act.turned(off = false)) } }
}

/** Turns on a text or steps that came from a settings file. */
@Composable
private fun TurnOn(act: Act, onClick: () -> Unit) {
    if (act.isOff) TextButton(onClick = onClick) { Text(stringResource(R.string.action_turn_on)) }
}

/** Times the touchpad speed in Settings, in tenths. Saved as the finger lets go. */
@Composable
private fun SpeedSlider(speed: Float, onSpeed: (Float) -> Unit) {
    var at by remember(speed) { mutableFloatStateOf(speed) }
    val name = stringResource(R.string.pages_speed)
    val value = stringResource(R.string.settings_touchpad_sensitivity_value, at)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { SheetLabel(R.string.pages_speed) }
        Text(value, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(horizontal = 8.dp))
    }
    Slider(
        value = at,
        onValueChange = { at = (it * 10).roundToInt() / 10f },
        onValueChangeFinished = { onSpeed(at) },
        valueRange = PadOptions.SPEEDS,
        steps = 19,
        modifier = Modifier.padding(horizontal = 8.dp).semantics {
            contentDescription = name
            stateDescription = value
        },
    )
}
