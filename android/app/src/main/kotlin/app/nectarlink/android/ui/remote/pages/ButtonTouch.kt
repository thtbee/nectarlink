// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.os.SystemClock
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput

/** What a finger does on a button. */
internal class ButtonTouch(
    val onTap: () -> Unit,
    /** For a button that's held or repeats; null when only a tap counts. */
    val onHold: ButtonHold? = null,
)

/** The finger goes [down] and [up] on a button that stays down, or repeats. */
internal class ButtonHold(
    val down: () -> Unit,
    val up: () -> Unit,
    /** A tap does it as on any button; only holding does more: a button that repeats. */
    val tapsToo: Boolean = false,
    /** Holding did something this time, so lifting the finger isn't a tap. */
    val didSomething: () -> Boolean = { false },
)

/** What a finger does on [button] of a page. [onTurnOn]: it came turned off from a settings file, and is tapped. */
internal fun touchOf(button: PageButton, presses: Presses, buzz: () -> Unit, onTurnOn: (PageButton) -> Unit): ButtonTouch {
    if (button.act.isOff) return ButtonTouch(onTap = { onTurnOn(button) })
    val repeats = Presses.repeatsWhileHeld(button)
    return ButtonTouch(
        onTap = {
            buzz()
            presses.tapped(button)
        },
        onHold = when {
            repeats -> ButtonHold(
                down = { presses.pressed(button) },
                up = { presses.released(button) },
                tapsToo = true,
                didSomething = { presses.repeated == button.id },
            )
            button.press == Press.HELD -> ButtonHold(
                down = {
                    buzz()
                    presses.pressed(button)
                },
                up = { presses.released(button) },
            )
            else -> null
        },
    )
}

/** The longest a finger's click comes after it. */
private const val CLICK_AFTER_MS = 200L

/** [ButtonTouch] for a button that has a click of its own: its [onClick] and what goes on it. */
internal class Touchable(val onClick: () -> Unit, val modifier: Modifier)

@Composable
internal fun rememberTouchable(touch: ButtonTouch): Touchable {
    val currentTap by rememberUpdatedState(touch.onTap)
    val currentHold by rememberUpdatedState(touch.onHold)
    // A finger has done it by the time its click comes; TalkBack and a keyboard only click.
    val fingerUp = remember { longArrayOf(0L) }
    val held = touch.onHold != null
    return remember(held) {
        Touchable(
            onClick = {
                val hold = currentHold
                val byFinger = SystemClock.uptimeMillis() - fingerUp[0] < CLICK_AFTER_MS
                when {
                    hold == null -> currentTap()
                    hold.tapsToo -> if (!byFinger || !hold.didSomething()) currentTap()
                    !byFinger -> {
                        hold.down()
                        hold.up()
                    }
                }
            },
            modifier = if (!held) Modifier else Modifier.pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    currentHold?.down?.invoke()
                    try {
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            val finger = event.changes.firstOrNull { it.id == down.id && it.pressed } ?: break
                            // A swipe that begins on it isn't holding it.
                            val moved = (finger.position - down.position).getDistance() > viewConfiguration.touchSlop
                            if (moved && currentHold?.let { it.tapsToo && !it.didSomething() } == true) break
                        }
                    } finally {
                        fingerUp[0] = SystemClock.uptimeMillis()
                        currentHold?.up?.invoke()
                    }
                }
            },
        )
    }
}
