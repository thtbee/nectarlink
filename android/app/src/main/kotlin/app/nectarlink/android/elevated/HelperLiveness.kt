// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * Whether the helper still answers (#528). Its connection can stay open while
 * nothing on the other end serves it, and then Elevated said it ran while
 * nothing worked, mostly after an update. The app asks it (`PING <seq>`, which
 * it answers `SW <seq> ok`) a while after it starts, and now and then while
 * Elevated's settings are on screen. A helper that misses [MISSES] answers in a
 * row is taken as gone: its connection is closed, as if it had stopped.
 */
internal object HelperLiveness {
    /** How long one answer may take: the helper does input on the same line, a little at a time. */
    const val ANSWER_MS = 3_000L

    /** Missed answers in a row before the helper counts as gone. */
    const val MISSES = 3

    /** An answer this recent (any `SW` line) needs no asking. */
    const val RECENT_MS = 10_000L

    /** How long after the helper starts it's asked, once it has settled in. */
    const val AFTER_START_MS = 15_000L

    /** How often it's asked while Elevated's settings are on screen. */
    const val WHILE_SHOWN_MS = 15_000L

    enum class Next {
        /** It answered: nothing to do. */
        ALIVE,

        /** No answer yet: ask once more. */
        ASK_AGAIN,

        /** No answer, [MISSES] times in a row: it's gone. */
        GONE,
    }

    /** What follows a ping: [answered] or not, after [missedBefore] missed in a row. */
    fun afterPing(answered: Boolean, missedBefore: Int): Next = when {
        answered -> Next.ALIVE
        missedBefore + 1 >= MISSES -> Next.GONE
        else -> Next.ASK_AGAIN
    }

    /**
     * Whether to ask at [now] (uptime): not when it last answered ([heard],
     * null: not yet) under [RECENT_MS] ago, nor while a change it was sent
     * still waits for its answer ([awaiting]), which may take a while and
     * says as much.
     */
    fun due(now: Long, heard: Long?, awaiting: Boolean): Boolean =
        !awaiting && (heard == null || now - heard >= RECENT_MS)
}
