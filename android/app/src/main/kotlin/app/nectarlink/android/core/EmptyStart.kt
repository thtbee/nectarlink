// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.StartEmpty

/** What this phone can start without (#1810). The words are saved: never rename them. */
enum class StartEmptyKind(val word: String) {
    CLIPBOARD("clipboard"),
    TRANSFERS("transfers"),
    CHATS("chats"),
    TIMELINE("timeline"),
    ;

    companion object {
        /** The kinds in a saved [value], words with commas between them. An unknown word is none. */
        fun read(value: String?): Set<StartEmptyKind> {
            val words = value.orEmpty().split(',')
            return entries.filterTo(linkedSetOf()) { it.word in words }
        }

        fun write(kinds: Set<StartEmptyKind>): String = entries.filter { it in kinds }.joinToString(",") { it.word }
    }
}

/** [this] as the core takes it. */
internal fun Set<StartEmptyKind>.forCore() = StartEmpty(
    clipboard = StartEmptyKind.CLIPBOARD in this,
    transfers = StartEmptyKind.TRANSFERS in this,
    chats = StartEmptyKind.CHATS in this,
    timeline = StartEmptyKind.TIMELINE in this,
)

/**
 * Whether the core's next start is the first since NectarLink was closed, and so the one that
 * starts empty. A new process counts (after a reboot, a crash, or when Android ended the app),
 * and so does Quit, which can leave the process there. The core also stops while the app is in
 * the background without its service, and starts again as the app is opened: that's no new start.
 */
internal class EmptyStart {
    private var closes = 1
    private var started = 0

    /** NectarLink was closed: what comes next is a new session. */
    @Synchronized
    fun closed() {
        closes++
    }

    /** For [done] once the core runs, or null when this session's core only starts again. */
    @Synchronized
    fun due(): Int? = closes.takeIf { it != started }

    /** The core runs since the close [due] gave. One that failed to start leaves it due. */
    @Synchronized
    fun done(close: Int) {
        started = close
    }
}

/**
 * The state without the lists of a session that's over, so no screen or widget shows them until
 * the core has started and they're read again, without [kinds].
 */
internal fun CoreState.withoutHistory(kinds: Set<StartEmptyKind>): CoreState = if (kinds.isEmpty()) {
    this
} else {
    copy(
        transfers = if (StartEmptyKind.TRANSFERS in kinds) transfers.withoutFinished() else transfers,
        clipboardHistory = emptyList(),
        timeline = emptyList(),
        timelineTotal = 0u,
        timelineHasMore = false,
    )
}
