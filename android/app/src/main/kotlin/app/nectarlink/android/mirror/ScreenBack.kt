// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * When the phone's screen, turned off while a PC mirrors it, lights again by
 * itself (#1424), so nobody is left with a dark phone: it's picked up (the
 * Elevated helper sees a touch or a volume key), or a call rings or an alarm
 * goes off. The PC is told why, and the screen stays on for the rest of that
 * mirroring unless the PC turns it off again.
 */
internal object ScreenBack {
    /**
     * Notifications that light the screen, each once: a call's or an alarm's
     * full-screen notification, which Android posts again as it updates, by
     * its key and its time. An alarm that goes off again has a new time.
     */
    class Alerts(private val keep: Int = 16) {
        private val seen = LinkedHashSet<String>()

        /** Whether the notification [key] posted for time [at] lights the screen: not seen before. */
        @Synchronized
        fun firstTime(key: String, at: Long): Boolean {
            if (!seen.add("$key@$at")) return false
            while (seen.size > keep) seen.remove(seen.first())
            return true
        }
    }
}
