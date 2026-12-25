// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.Link
import app.nectarlink.core.PairedDevice

/** What a PC's new link means to the work done when it connects. */
internal object LinkChanges {
    /**
     * Whether [now] is the same connection as [before], with only its round-trip time changed:
     * online both times, on the same path and through the same session. The sessions are the
     * core's session numbers for the PC when the link was seen ([sessionBefore]) and now
     * ([sessionNow]). A PC whose app restarts dials again, and its new session replaces the old
     * one with no Offline between, often on the same path: only these numbers tell it apart. An
     * unknown number (the PC went offline again before it was read) says nothing either way.
     */
    fun sameConnection(before: Link?, now: Link, sessionBefore: ULong?, sessionNow: ULong?): Boolean {
        val samePath = before is Link.Online && now is Link.Online &&
            before.relayed == now.relayed && before.usb == now.usb && before.usbNetwork == now.usbNetwork &&
            before.bluetooth == now.bluetooth
        val newSession = sessionBefore != null && sessionNow != null && sessionBefore != sessionNow
        return samePath && !newSession
    }

    /**
     * Shows the links as the core has them now. One that changed after the devices were read and
     * before they were shown was told to an app that didn't know the device yet, and the core says
     * it again only once the round-trip time moves: a PC connected meanwhile stayed "Offline". So
     * [read] them and [show] them until they're read the same twice. A change after that comes as
     * its own event, to an app that knows the device.
     */
    fun catchUp(read: () -> List<PairedDevice>?, show: (List<PairedDevice>) -> Unit) {
        var shown: List<Pair<String, Any>>? = null
        repeat(MAX_LOOKS) {
            val now = read() ?: return
            // The round-trip time is no news here.
            val links = now.map { it.id to way(it.link) }
            if (links == shown) return
            show(now)
            shown = links
        }
    }

    private fun way(link: Link): Any = when (link) {
        is Link.Online -> listOf(link.relayed, link.usb, link.usbNetwork, link.bluetooth)
        is Link.Offline -> "offline"
        else -> link
    }

    /** A link that changes at every look is on its own way: its events are what counts. */
    private const val MAX_LOOKS = 5
}
