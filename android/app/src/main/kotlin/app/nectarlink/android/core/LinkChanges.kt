// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import app.nectarlink.core.Link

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
}
