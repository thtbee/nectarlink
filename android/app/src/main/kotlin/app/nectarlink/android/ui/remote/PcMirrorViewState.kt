// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import app.nectarlink.core.PenSample

/**
 * The state [PcMirrorView] shares with the pieces it draws (the pointer
 * gestures and the overlay). The view remembers each state with its own keys
 * and passes it in here, so a state starts over exactly when it did before
 * the view was split: a new holder comes with any new state.
 */
@Stable
internal class PcMirrorViewState(
    val swipe: ScreenSwipeState,
    val pressRef: PressRef,
    val pen: PenTracker,
    zoomState: MutableState<PcZoom>,
    pointerPosState: MutableState<PointerPos>,
    lastTouchPosState: MutableState<PointerPos?>,
    mouseHoldingState: MutableState<Boolean>,
    showMouseHintState: MutableState<Boolean>,
    penNearState: MutableState<Boolean>,
    penMarkState: MutableState<PenSample?>,
    penHoveringState: MutableState<Boolean>,
    penInUseState: MutableState<Boolean>,
) {
    /** The pinch zoom of the selected source. */
    var zoom: PcZoom by zoomState

    /** Mouse mode's pointer, 0..1 on the PC's screen. */
    var pointerPos: PointerPos by pointerPosState

    /** Where the last touch on this screen landed, for Mouse mode's first pointer. */
    var lastTouchPos: PointerPos? by lastTouchPosState

    /** Mouse mode holds the left button down. */
    var mouseHolding: Boolean by mouseHoldingState

    /** Mouse mode's one-time hint shows. */
    var showMouseHint: Boolean by showMouseHintState

    /** The stylus is near the screen. */
    var penNear: Boolean by penNearState

    /** The newest pen sample while it was near, for the hover ring. */
    var penMark: PenSample? by penMarkState

    /** The pen hovers rather than touches. */
    var penHovering: Boolean by penHoveringState

    /** Low latency for the pen, from when it comes near until a while after it goes. */
    var penInUse: Boolean by penInUseState
}
