// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import org.junit.Assert.assertEquals
import org.junit.Test

/** The clip notice over Home's dock (#1197) lists only clips, newest first. */
class HomeClipNoticeTest {

    private fun item(id: String, kind: FfiQueueKind, createdAtMs: Long) = QueueItemUi(
        id = id,
        peerId = "pc",
        peerName = "Desk",
        kind = kind,
        title = id,
        detail = "",
        totalBytes = 1L,
        createdAtMs = createdAtMs,
        expiresAtMs = createdAtMs + 1_000L,
        attempts = 0,
        status = FfiQueueStatus.Waiting,
        error = null,
    )

    @Test
    fun onlyClipsNewestFirst() {
        val queue = listOf(
            item("old clip", FfiQueueKind.CLIPBOARD, 1_000L),
            item("photo", FfiQueueKind.FILES, 5_000L),
            item("image", FfiQueueKind.CLIPBOARD_IMAGE, 3_000L),
            item("link", FfiQueueKind.LINK, 4_000L),
            item("same time, queued later", FfiQueueKind.CLIPBOARD, 3_000L),
        )
        assertEquals(
            listOf("same time, queued later", "image", "old clip"),
            pendingClipsNewestFirst(queue).map { it.id },
        )
    }

    @Test
    fun nothingWhenNoClipsWait() {
        assertEquals(emptyList<QueueItemUi>(), pendingClipsNewestFirst(listOf(item("photo", FfiQueueKind.FILES, 1L))))
    }
}
