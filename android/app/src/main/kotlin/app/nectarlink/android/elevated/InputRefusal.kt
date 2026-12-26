// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * Whether the phone refuses the helper's taps and keys. Xiaomi, Redmi and
 * POCO phones refuse them until USB debugging (Security settings) is on, and
 * the helper says so once (`BLOCKED`). Until a helper starts again, the PC's
 * input on the phone's own screen goes to Assist when it's on, rather than to
 * a helper whose every tap is dropped (#1288). App windows have no Assist
 * fallback, so their PC is always told when the helper's input is refused (#1509).
 */
internal class InputRefusal {
    @Volatile var refused: Boolean = false
        private set

    /** App windows already told that this helper's input is refused. */
    private val notifiedAppWindows = java.util.Collections.synchronizedSet(HashSet<Pair<String, UInt>>())

    /** The helper said the phone refused an event it sent. */
    fun blocked() {
        refused = true
    }

    /** A helper started (or the system service connected): it's worth trying again. */
    fun helperStarted() {
        refused = false
        notifiedAppWindows.clear()
    }

    /** Whether the PC's input still goes to the helper, with Assist [assistRunning] or not. */
    fun toHelper(assistRunning: Boolean): Boolean = !(refused && assistRunning)

    /**
     * Whether a refusal should be reported to the PC for this mirroring: always
     * for an [appWindow] (Assist can't take over a virtual display's input), and
     * for the phone's own screen only when Assist isn't running to take over.
     */
    fun shouldNotifyPc(assistRunning: Boolean, appWindow: Boolean): Boolean = appWindow || !assistRunning

    /** Notes that an app window (`pcId`, `session`) was told; false if it already was. */
    fun markAppWindowNotified(pcId: String, session: UInt): Boolean = notifiedAppWindows.add(pcId to session)

    /**
     * When input arrives for an app window after an earlier mirroring already
     * saw the helper refused (so the helper won't send `BLOCKED` again): true
     * once per window so its PC learns why taps don't land (#1509).
     */
    fun notifyBlockedAppWindow(pcId: String, session: UInt): Boolean =
        refused && notifiedAppWindows.add(pcId to session)

    /** The app window closed; a future window on the same session may be told anew. */
    fun forgetWindow(pcId: String, session: UInt) {
        notifiedAppWindows.remove(pcId to session)
    }
}
