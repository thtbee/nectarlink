// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.annotation.StringRes
import app.nectarlink.android.R

/** What fingers do on the pad, and what each does until someone changes it. Two fingers always scroll. */
internal enum class PadGesture(val saved: String, @StringRes val title: Int, standard: String) {
    TAP("tap", R.string.pages_gesture_tap, "left_click"),
    HOLD("hold", R.string.pages_gesture_hold, "nothing"),
    TAP_2("tap_2", R.string.pages_gesture_tap_2, "right_click"),
    SPREAD("spread", R.string.pages_gesture_spread, "zoom_in"),
    PINCH("pinch", R.string.pages_gesture_pinch, "zoom_out"),
    TAP_3("tap_3", R.string.pages_gesture_tap_3, "search"),
    UP_3("up_3", R.string.pages_gesture_up_3, "task_view"),
    DOWN_3("down_3", R.string.pages_gesture_down_3, "show_desktop"),
    LEFT_3("left_3", R.string.pages_gesture_left_3, "app_previous"),
    RIGHT_3("right_3", R.string.pages_gesture_right_3, "app_next"),
    TAP_4("tap_4", R.string.pages_gesture_tap_4, "notifications"),
    UP_4("up_4", R.string.pages_gesture_up_4, "task_view"),
    DOWN_4("down_4", R.string.pages_gesture_down_4, "show_desktop"),
    LEFT_4("left_4", R.string.pages_gesture_left_4, "desktop_next"),
    RIGHT_4("right_4", R.string.pages_gesture_right_4, "desktop_previous"),
    ;

    val standard: Act = Act.Named(standard)

    companion object {
        /** The ones [surface] knows. */
        fun of(surface: Surface): List<PadGesture> = when (surface) {
            Surface.TOUCHPAD -> entries
            Surface.AIR_MOUSE -> listOf(TAP, TAP_2)
            else -> emptyList()
        }
    }
}
