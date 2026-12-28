// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.os.SystemClock

/**
 * One Allow for a PC that has to ask ([MirrorAsk]) covers the screen and its app windows
 * alike: an app window reaches any app, so the two aren't asked apart. It lasts while the PC
 * sees either and [AFTER_MS] longer, so changing from one to the other, a new quality or a
 * short drop of the link doesn't ask again. Stop on the phone ends it at once. Only in
 * memory: after a restart the PC asks.
 */
internal object ScreenYes {
    const val AFTER_MS = 60_000L

    /** When each PC's yes was given, or what it was for last ended (elapsed realtime). */
    private val given = HashMap<String, Long>()

    @Synchronized
    fun give(pcId: String, now: Long = SystemClock.elapsedRealtime()) {
        given[pcId] = now
    }

    /** The PC's screen or its last app window ended, and not from this phone. */
    @Synchronized
    fun ended(pcId: String, now: Long = SystemClock.elapsedRealtime()) {
        if (pcId in given) given[pcId] = now
    }

    @Synchronized
    fun takeBack(pcId: String) {
        given -= pcId
    }

    fun covers(pcId: String): Boolean =
        covers(pcId, seen = MirrorService.sharesScreenWith(pcId) || AppWindows.openFor(pcId), now = SystemClock.elapsedRealtime())

    /** [seen]: the PC sees the screen or an app window now. */
    @Synchronized
    internal fun covers(pcId: String, seen: Boolean, now: Long): Boolean =
        given[pcId]?.let { seen || now - it < AFTER_MS } == true
}
