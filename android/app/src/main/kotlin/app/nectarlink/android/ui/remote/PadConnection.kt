// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.core.Core
import app.nectarlink.core.Link
import kotlinx.coroutines.delay

/** How long until the PC is asked again while it doesn't allow this phone's input. */
private const val ASK_AGAIN_MS = 1_500L

/** How long until a PC that didn't answer, though it's connected, is tried again. */
private const val TRY_AGAIN_MS = 2_000L

/** How often the PC is asked, while playing, whether it still takes this phone's input. */
internal const val STILL_ALLOWED_MS = 2_000L

/** Why no controller can be plugged in over [link], or null when the PC can be asked. */
internal fun padBlockedBy(link: Link): Core.PadAccess? = when {
    link !is Link.Online -> Core.PadAccess.Offline
    link.bluetooth -> Core.PadAccess.OnlyBluetooth
    else -> null
}

/**
 * Plugs the controller in with [plugIn], asking again while the PC doesn't allow it, and then
 * keeps an eye on it with [check]: turning this phone's input off on the PC unplugs the controller
 * there and drops every update without a word. [onAccess] gets each answer. Returns when only the
 * user can go on ("Try again").
 *
 * [check] carries no buttons or sticks: an old state that arrived late, after newer updates, would
 * press them again.
 */
internal suspend fun keepPadPluggedIn(
    plugIn: suspend () -> Core.PadAccess,
    check: suspend () -> Core.RemoteAccess,
    onAccess: (Core.PadAccess) -> Unit,
) {
    while (true) {
        val access = plugIn()
        onAccess(access)
        when (access) {
            Core.PadAccess.Denied -> delay(ASK_AGAIN_MS)
            // The link is there, or this wouldn't run: the PC just didn't answer in time.
            Core.PadAccess.Offline -> delay(TRY_AGAIN_MS)
            Core.PadAccess.Allowed -> {
                do {
                    delay(STILL_ALLOWED_MS)
                } while (check() != Core.RemoteAccess.Denied)
            }
            else -> return
        }
    }
}
