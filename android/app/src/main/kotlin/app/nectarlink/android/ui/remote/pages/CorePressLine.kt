// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import app.nectarlink.android.core.Core
import app.nectarlink.android.media.PcMedia
import app.nectarlink.core.MediaAction

/**
 * Sends presses to the PC [pcId] through the core. What a press does on this phone, and Deck buttons,
 * go to the screen that shows it.
 */
internal class CorePressLine(
    private val core: Core,
    private val pcId: String,
    private val onStatus: (Core.RemoteAccess) -> Unit,
    private val onDeck: (tile: String, done: (Boolean) -> Unit) -> Unit,
    private val onGoTo: (String) -> Unit,
    private val onPhone: (PhoneAction) -> Unit,
    private val onRefused: (Lack) -> Unit,
) : PressLine {
    override fun send(order: Order.ToPc, done: (Boolean) -> Unit) {
        val status = { access: Core.RemoteAccess ->
            onStatus(access)
            done(access == Core.RemoteAccess.Allowed)
        }
        when (order) {
            is Order.Key -> core.remoteKey(pcId, order.key, order.mods, status)
            is Order.Text -> core.remoteText(pcId, order.text, onStatus = status)
            is Order.Click -> core.remoteButton(pcId, order.button, "click", status)
            is Order.Slide -> core.remoteSlide(pcId, order.action, status)
            is Order.Gesture -> gesture(order.name, status)
            is Order.Wheel -> core.remoteScroll(pcId, 0f, order.notches).also { done(true) }
            is Order.Volume -> volume(order.step).also { done(true) }
            is Order.Media -> media(order.key).also { done(true) }
            is Order.DeckTile -> onDeck(order.tile, done)
        }
    }

    override fun deck(tile: String, done: (Boolean) -> Unit) = onDeck(tile, done)

    override fun goTo(page: String) = onGoTo(page)

    override fun onPhone(what: PhoneAction) = onPhone.invoke(what)

    override fun refused(why: Lack) = onRefused(why)

    /** The one place held keys leave the phone. */
    override fun hold(held: Held) = sendHold(core, pcId, held, onStatus)

    override fun mouseButton(button: String, down: Boolean) =
        core.remoteButton(pcId, button, if (down) "down" else "up", onStatus)

    private fun gesture(name: String, status: (Core.RemoteAccess) -> Unit) {
        core.remoteGesture(pcId, name, status)
        // The app switcher stays open until it hears that the fingers are gone.
        if (name == "switcher_next" || name == "switcher_previous") core.remoteGesture(pcId, "switcher_done")
    }

    /** A step as the phone's volume buttons take while the PC plays; 0 mutes it or turns it on again. */
    private fun volume(step: Int) {
        val state = core.state.value.device(pcId)?.deckState ?: return
        if (step == 0) return core.setPcAudio(pcId, muted = !state.muted, byKeys = true)
        val steps = (PcMedia.toSteps(state.volume.toInt()) + step).coerceIn(0, PcMedia.VOLUME_STEPS)
        val unmute = if (step > 0 && state.muted) false else null
        core.setPcAudio(pcId, volume = steps * 100 / PcMedia.VOLUME_STEPS, muted = unmute, byKeys = true)
    }

    /** To what plays there, or played last. */
    private fun media(key: String) {
        val player = core.pcMedia.all.value.firstOrNull { it.pc == pcId }?.player ?: return
        val action = when (key) {
            "media_next" -> MediaAction.NEXT
            "media_previous" -> MediaAction.PREVIOUS
            else -> if (player.playing) MediaAction.PAUSE else MediaAction.PLAY
        }
        core.pcMedia.command(pcId, player.id, action)
    }
}
