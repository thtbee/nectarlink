// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import androidx.core.content.edit

/**
 * Sound on phone: the PC's sound comes with its screen while the phone views it,
 * the way Play on phone and Phone speaker send it. Off until the user turns it on,
 * then remembered for every PC.
 */
internal object PcViewerSound {
    /** Offered by a PC that sends its sound with its screen when asked. */
    const val CAPABILITY = "mirror.capture.sound"

    internal const val PREFS = "pc_viewer"
    internal const val KEY = "sound_on_phone"

    fun isOn(context: Context): Boolean =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY, false)

    fun setOn(context: Context, on: Boolean) {
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(KEY, on) }
    }

    /** Whether the switch is offered: for the PC's screen, from a PC that sends its sound. */
    fun offered(watching: Boolean, pcSends: Boolean): Boolean = !watching && pcSends

    /**
     * Whether a view asks the PC for its sound. A player watched with Play on phone
     * always has its sound, so this is about the screen only; an older PC isn't asked.
     */
    fun asks(switchOn: Boolean, watching: Boolean, pcSends: Boolean): Boolean =
        switchOn && offered(watching, pcSends)
}
