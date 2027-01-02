// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaPlayer
import org.junit.Assert.assertEquals
import org.junit.Test

// A PC's own music, shown on the phone by a music app on both, doesn't go
// back to the PC as the phone's (#1909).
class PcStandInsTest {
    private var clock = 10_000L
    private val tasks = mutableListOf<Pair<Long, () -> Unit>>()
    private val shared = mutableListOf<List<String>>()
    private val standIns = PcStandIns(
        now = { clock },
        later = { delay, task -> tasks += clock + delay to task },
    ) { players -> shared += players.map { it.id } }

    private fun pass(ms: Long) {
        clock += ms
        val due = tasks.filter { it.first <= clock }
        tasks.removeAll(due)
        due.forEach { it.second() }
    }

    private fun player(id: String, title: String?, playing: Boolean = true) = MediaPlayer(
        id = id,
        app = id,
        title = title,
        artist = null,
        album = null,
        playing = playing,
        duration = null,
        position = null,
        actions = listOf(MediaAction.PLAY, MediaAction.PAUSE),
        artKey = null,
        art = null,
    )

    @Test
    fun `what the PC plays itself isn't shared with it again`() {
        standIns.pcs(listOf(player("chromium", "One More Time")))
        standIns.phone(listOf(player("music", " one more time"), player("radio", "News")), remote = setOf("music"))
        assertEquals(listOf(listOf("radio")), shared)
    }

    @Test
    fun `it goes as soon as the PC says it plays it`() {
        standIns.phone(listOf(player("music", "One More Time")), remote = setOf("music"))
        standIns.pcs(listOf(player("chromium", "One More Time")))
        assertEquals(listOf(listOf("music"), emptyList<String>()), shared)
    }

    @Test
    fun `the same song on the phone itself is the phone's`() {
        standIns.pcs(listOf(player("chromium", "One More Time", playing = false)))
        standIns.phone(listOf(player("music", "One More Time")), remote = emptySet())
        assertEquals(listOf(listOf("music")), shared)
    }

    @Test
    fun `what plays on a TV is shared`() {
        standIns.pcs(listOf(player("chromium", "One More Time")))
        standIns.phone(listOf(player("tv", "A film"), player("nameless", null)), remote = setOf("tv", "nameless"))
        pass(60_000)
        assertEquals(listOf(listOf("tv", "nameless")), shared)
    }

    @Test
    fun `the next track doesn't show it for a moment, whoever says it first`() {
        standIns.pcs(listOf(player("chromium", "One")))
        standIns.phone(listOf(player("music", "One")), remote = setOf("music"))
        pass(60_000)
        standIns.pcs(listOf(player("chromium", "Two")))
        pass(500)
        standIns.phone(listOf(player("music", "Two")), remote = setOf("music"))
        pass(60_000)
        standIns.phone(listOf(player("music", "Three")), remote = setOf("music"))
        pass(500)
        standIns.pcs(listOf(player("chromium", "Three")))
        pass(60_000)
        assertEquals(emptySet<String>(), shared.flatten().toSet())
    }

    @Test
    fun `it's shared again once it plays elsewhere`() {
        standIns.pcs(listOf(player("chromium", "One")))
        standIns.phone(listOf(player("music", "One")), remote = setOf("music"))
        // The PC's player closed, and the app plays on a TV now.
        pass(60_000)
        standIns.pcs(emptyList())
        pass(PcStandIns.SETTLE_MS)
        assertEquals(listOf(emptyList<String>(), listOf("music")), shared)
        // Or on the phone: at once.
        standIns.pcs(listOf(player("chromium", "One")))
        standIns.phone(listOf(player("music", "One")), remote = emptySet())
        assertEquals(listOf("music"), shared.last())
    }

    @Test
    fun `a PC stand-in playing does not report the phone itself as playing`() {
        val phonePlaying = mutableListOf<Boolean>()
        val filtered = PcStandIns(
            now = { clock },
            later = { delay, task -> tasks += clock + delay to task },
        ) { players -> phonePlaying += players.any { it.playing } }

        filtered.phone(listOf(player("music", "One More Time", playing = true)), remote = setOf("music"))
        filtered.pcs(listOf(player("chromium", "One More Time", playing = true)))
        assertEquals(listOf(true, false), phonePlaying)

        // Local playback still marks the phone as playing, and pausing clears it.
        filtered.phone(
            listOf(player("music", "One More Time", playing = true), player("podcast", "Episode 1", playing = true)),
            remote = setOf("music"),
        )
        filtered.phone(
            listOf(player("music", "One More Time", playing = true), player("podcast", "Episode 1", playing = false)),
            remote = setOf("music"),
        )
        assertEquals(listOf(true, false, true, false), phonePlaying)
    }
}
