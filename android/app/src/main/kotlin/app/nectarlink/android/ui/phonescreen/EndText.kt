// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.core.PhoneScreenEnd

/** What the viewer offers when the screen doesn't show. */
internal enum class AfterEnd {
    /** Asks once more. */
    ASK_AGAIN,

    /** Stops showing this device's own screen, then asks. */
    STOP_MINE,

    /** Nothing here helps: only Close. */
    CLOSE,
}

/** What the viewer says when the other phone's screen doesn't show, or doesn't any more. Both take its name. */
internal data class EndText(@StringRes val title: Int, @StringRes val text: Int?, val then: AfterEnd = AfterEnd.ASK_AGAIN)

internal fun endText(why: PhoneScreenEnd): EndText = when (why) {
    PhoneScreenEnd.REFUSED -> EndText(R.string.see_screen_refused, R.string.see_screen_refused_text)
    PhoneScreenEnd.NO_ANSWER -> EndText(R.string.see_screen_no_answer, null)
    PhoneScreenEnd.LOCKED -> EndText(R.string.see_screen_locked, R.string.see_screen_locked_text)
    PhoneScreenEnd.STOPPED -> EndText(R.string.see_screen_stopped, null)
    PhoneScreenEnd.TIME_UP -> EndText(R.string.see_screen_time_up, R.string.see_screen_time_up_text)
    PhoneScreenEnd.LEFT -> EndText(R.string.see_screen_left, R.string.see_screen_again_text)
    PhoneScreenEnd.LOST -> EndText(R.string.see_screen_lost, R.string.see_screen_again_text)
    PhoneScreenEnd.NOT_LOCAL -> EndText(R.string.see_screen_far, R.string.see_screen_far_text)
    PhoneScreenEnd.FAILED -> EndText(R.string.see_screen_failed, null)
    PhoneScreenEnd.PAUSED -> EndText(R.string.see_screen_paused, R.string.see_screen_paused_text, AfterEnd.CLOSE)
    PhoneScreenEnd.BUSY -> EndText(R.string.see_screen_busy, R.string.see_screen_busy_text)
    PhoneScreenEnd.SEES_YOURS -> EndText(R.string.see_screen_sees_yours, R.string.see_screen_sees_yours_text, AfterEnd.STOP_MINE)
    PhoneScreenEnd.CANT_ASK -> EndText(R.string.see_screen_cant_ask, R.string.see_screen_cant_ask_text)
    PhoneScreenEnd.OFF -> EndText(R.string.see_screen_off, R.string.see_screen_off_text, AfterEnd.CLOSE)
    PhoneScreenEnd.TOO_OLD -> EndText(R.string.see_screen_old, R.string.see_screen_old_text, AfterEnd.CLOSE)
}
