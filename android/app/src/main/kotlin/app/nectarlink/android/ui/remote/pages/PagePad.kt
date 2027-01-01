// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.remote.AirMouse
import app.nectarlink.android.ui.remote.AirMousePad
import app.nectarlink.android.ui.remote.LaserPad
import app.nectarlink.android.ui.remote.PadUse
import app.nectarlink.android.ui.remote.ScrollWheelStrip
import app.nectarlink.android.ui.remote.TouchpadSurface

/** The pad of [page]: a touchpad, the Air mouse or the laser, with its strip. */
@Composable
internal fun PagePad(
    page: ControlPage,
    stage: PageStage,
    presses: Presses,
    names: ActNames,
    air: AirMouse?,
    modifier: Modifier,
    onHeldChange: (Boolean) -> Unit,
) {
    val pcId = stage.device.id
    val pcName = stage.device.name
    fun does(gesture: PadGesture) = presses.once(page.does(gesture), fromPad = true)
    when (page.surface) {
        Surface.TOUCHPAD -> TouchpadSurface(
            pcId = pcId,
            core = stage.core,
            sensitivity = stage.sensitivity * page.pad.speed,
            onStatus = stage.onStatus,
            modifier = modifier,
            onDraggingChange = onHeldChange,
            use = touchpadUse(page, presses, names),
        )
        Surface.AIR_MOUSE -> Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val strip = @Composable {
                if (page.pad.strip != Strip.HIDDEN) {
                    ScrollWheelStrip(pcId, stage.core, Modifier.fillMaxHeight().width(34.dp), flipped = page.pad.stripFlipped)
                }
            }
            if (page.pad.strip == Strip.LEFT) strip()
            LaunchedEffect(air?.padHeld) { onHeldChange(air?.padHeld == true) }
            if (air != null) AirMousePad(air, pcId, pcName, stage.core, airHint(page, names), Modifier.weight(1f)) { secondFinger ->
                does(if (secondFinger) PadGesture.TAP_2 else PadGesture.TAP)
            }
            if (page.pad.strip != Strip.LEFT) strip()
        }
        Surface.LASER -> LaserPad(
            pcId = pcId,
            pcName = pcName,
            core = stage.core,
            hint = if (turnsSlides(page.volume)) stringResource(R.string.remote_volume_hint) else null,
            modifier = modifier,
            pageActive = stage.active,
            onHeldChange = onHeldChange,
        )
        Surface.SCREEN, Surface.NONE -> Unit
    }
}

/** What the touchpad of [page] does with fingers, and says it does. */
@Composable
internal fun touchpadUse(page: ControlPage, presses: Presses, names: ActNames): PadUse {
    val tap = names.title(page.does(PadGesture.TAP))
    return PadUse(
        options = page.pad,
        changed = page.gestures,
        onGesture = { presses.once(page.does(it), fromPad = true) },
        onArrow = { presses.once(Act.Named(it)) },
        hint = when {
            page.pad.moves == Moves.PAGE -> stringResource(R.string.pages_pad_hint_scroll, tap)
            page.pad.moves == Moves.ARROWS -> stringResource(R.string.pages_pad_hint_arrows, tap)
            // Its own words only while a tap clicks and two fingers right-click.
            PadGesture.TAP in page.gestures || PadGesture.TAP_2 in page.gestures -> stringResource(R.string.pages_pad_hint_pointer, tap)
            else -> stringResource(R.string.remote_touchpad_hint)
        },
        tapName = tap,
        secondTapName = names.title(page.does(PadGesture.TAP_2)),
    )
}

@Composable
private fun airHint(page: ControlPage, names: ActNames): String =
    if (page.gestures.isEmpty()) stringResource(R.string.remote_air_hint)
    else stringResource(R.string.pages_pad_hint_air, names.title(page.does(PadGesture.TAP)))

/** Whether the volume buttons still turn the slides, as the hint on the laser says. */
private fun turnsSlides(volume: VolumeActs): Boolean =
    volume == VolumeActs(up = Act.Named("slide_previous"), down = Act.Named("slide_next"))
