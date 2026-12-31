// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.widget.Toast
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.deck.opensTouchpad
import app.nectarlink.android.ui.deck.rememberDeckTilePress
import app.nectarlink.android.ui.remote.isNumberedDeckTileId
import app.nectarlink.core.DeckTile
import kotlinx.coroutines.launch

/** A Deck button that can be pressed from a page: one with an ID of its own, that isn't Deck's touchpad. */
internal fun worksOnPages(tile: DeckTile): Boolean = !isNumberedDeckTileId(tile.id) && !opensTouchpad(tile)

/**
 * Presses buttons of the PC's Deck by their IDs, and says why one didn't work. Restart and Shut down ask
 * first. [allowed] is checked again as it's pressed; a new [session] closes the question.
 */
@Composable
internal fun rememberDeckPress(
    pcId: String,
    pcName: String,
    core: Core,
    onStatus: (Core.RemoteAccess) -> Unit,
    session: Any? = null,
    allowed: () -> Boolean = { true },
): (tile: String, done: (Boolean) -> Unit) -> Unit {
    val context = LocalContext.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val waiting = remember(pcId, session) { HashMap<String, (Boolean) -> Unit>() }
    fun find(id: String): DeckTile? =
        core.state.value.device(pcId)?.takeIf { it.online }?.deckLayout?.pages.orEmpty().flatMap { it.tiles }.firstOrNull { it.id == id }
    val canPress = { tile: DeckTile -> allowed() && find(tile.id) == tile }
    val press = rememberDeckTilePress(pcId, pcName, session, canPress) { tile ->
        scope.launch {
            val done = waiting.remove(tile.id) ?: {}
            if (!canPress(tile)) return@launch done(false)
            val result = core.deckPress(pcId, tile.id)
            done(result == Core.DeckPressResult.Ok)
            val message = when (result) {
                Core.DeckPressResult.Ok, Core.DeckPressResult.Failed -> null
                Core.DeckPressResult.NotFound -> resources.getString(R.string.screen_controls_missing_tile)
                Core.DeckPressResult.Offline -> resources.getString(R.string.remote_offline_text, pcName)
                Core.DeckPressResult.Denied -> {
                    val access = core.remoteCheck(pcId)
                    onStatus(access)
                    val text = when (access) {
                        Core.RemoteAccess.Allowed -> R.string.deck_commands_denied_title
                        Core.RemoteAccess.Denied -> R.string.remote_denied_title
                        Core.RemoteAccess.Offline -> R.string.remote_offline_text
                        Core.RemoteAccess.Unsupported -> R.string.remote_unsupported_text
                    }
                    resources.getString(text, pcName)
                }
            }
            if (message != null) Toast.makeText(context, message, Toast.LENGTH_SHORT).show()
        }
    }
    return press@{ id, done ->
        val tile = find(id)?.takeIf(::worksOnPages) ?: return@press done(false)
        waiting[id] = done
        press(tile)
    }
}
