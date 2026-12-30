// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalView
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.deck.isBlocked

/** What the phone's volume buttons do now, in place of its volume. A button with nothing of its own stays the phone's. */
class VolumeButtons internal constructor(private val acts: VolumeActs, private val presses: Presses) {
    private fun act(keyCode: Int): Act? = when (keyCode) {
        KeyEvent.KEYCODE_VOLUME_UP -> acts.up
        KeyEvent.KEYCODE_VOLUME_DOWN -> acts.down
        else -> null
    }

    /** Whether the button [keyCode] is taken here. */
    fun takes(keyCode: Int): Boolean = act(keyCode) != null

    /** The button [keyCode] went down; [again] while it's held. Whether it did something. */
    fun press(keyCode: Int, again: Boolean): Boolean {
        val act = act(keyCode) ?: return false
        if (again && Actions.of(act)?.repeats != true) return false
        presses.once(act)
        return true
    }
}

/**
 * Whether [page] takes the volume buttons: only while it shows and the PC takes control.
 * `Offline` with the PC [online] is one press that got no answer: the next one goes out again.
 */
internal fun takesVolumeButtons(page: ControlPage, active: Boolean, online: Boolean, access: Core.RemoteAccess): Boolean =
    page.volume != VolumeActs() && active && online && !isBlocked(access)

/** Says what the volume buttons do while [page] shows. */
@Composable
internal fun ReportVolumeButtons(page: ControlPage, stage: PageStage, presses: Presses) {
    val report by rememberUpdatedState(stage.onVolumeButtons)
    val takes = takesVolumeButtons(page, stage.active, stage.device.online, stage.access)
    DisposableEffect(takes, page.volume, presses) {
        if (!takes) return@DisposableEffect onDispose {}
        report(VolumeButtons(page.volume, presses))
        onDispose { report(null) }
    }
}

/** The phone's vibration for a press, as [buzz] says. Android's own touch vibration setting still counts. */
@Composable
internal fun rememberBuzz(buzz: Buzz): () -> Unit {
    val view = LocalView.current
    return remember(view, buzz) {
        {
            when (buzz) {
                Buzz.OFF -> Unit
                Buzz.LIGHT -> view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                Buzz.STRONG -> view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            }
        }
    }
}
