// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.recorder

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RecordingPlaybackControllerTest {
    private class FakePlayer(val name: String) {
        var onPrepared: (() -> Unit)? = null
        var onCompletion: (() -> Unit)? = null
        var onError: (() -> Unit)? = null
        var started = 0
        var stopped = 0
        var released = 0
    }

    @Test
    fun `setup failure releases owned player and clears playing state`() {
        val created = mutableListOf<FakePlayer>()
        var uiPlayingId: String? = null
        val controller = RecordingPlaybackController(
            createPlayer = { FakePlayer("p${created.size + 1}").also { created.add(it) } },
            prepareAsync = { _, _, _, _, _ -> throw IllegalStateException("bad data source") },
            startPlayer = { it.started++ },
            stopPlayer = { it.stopped++ },
            releasePlayer = { it.released++ },
            onPlayingIdChanged = { uiPlayingId = it },
        )

        controller.toggle("rec-1", "/tmp/rec1.m4a")
        assertEquals(1, created.size)
        assertEquals(0, created[0].started)
        assertEquals(0, created[0].stopped)
        assertEquals(1, created[0].released)
        assertNull(controller.playingId)
        assertNull(uiPlayingId)
    }

    @Test
    fun `async prepare, start, and completion release once and reset playing id`() {
        val created = mutableListOf<FakePlayer>()
        var uiPlayingId: String? = null
        val controller = RecordingPlaybackController(
            createPlayer = { FakePlayer("p${created.size + 1}").also { created.add(it) } },
            prepareAsync = { player, _, onPrepared, onCompletion, onError ->
                player.onPrepared = onPrepared
                player.onCompletion = onCompletion
                player.onError = onError
            },
            startPlayer = { it.started++ },
            stopPlayer = { it.stopped++ },
            releasePlayer = { it.released++ },
            onPlayingIdChanged = { uiPlayingId = it },
        )

        controller.toggle("rec-1", "/tmp/rec1.m4a")
        assertEquals("rec-1", controller.playingId)
        assertEquals("rec-1", uiPlayingId)
        assertEquals(0, created[0].started)

        created[0].onPrepared?.invoke()
        assertEquals(1, created[0].started)
        assertEquals("rec-1", controller.playingId)

        created[0].onCompletion?.invoke()
        assertEquals(1, created[0].released)
        assertNull(controller.playingId)
        assertNull(uiPlayingId)
    }

    @Test
    fun `switching recordings while preparing ignores stale callbacks from previous player`() {
        val created = mutableListOf<FakePlayer>()
        var uiPlayingId: String? = null
        val controller = RecordingPlaybackController(
            createPlayer = { FakePlayer("p${created.size + 1}").also { created.add(it) } },
            prepareAsync = { player, _, onPrepared, onCompletion, onError ->
                player.onPrepared = onPrepared
                player.onCompletion = onCompletion
                player.onError = onError
            },
            startPlayer = { it.started++ },
            stopPlayer = { it.stopped++ },
            releasePlayer = { it.released++ },
            onPlayingIdChanged = { uiPlayingId = it },
        )

        controller.toggle("rec-1", "/tmp/rec1.m4a")
        val first = created[0]

        controller.toggle("rec-2", "/tmp/rec2.m4a")
        val second = created[1]

        assertEquals(0, first.stopped)
        assertEquals(1, first.released)
        assertEquals("rec-2", controller.playingId)
        assertEquals("rec-2", uiPlayingId)

        // Stale callbacks from first player must not start first or disrupt second.
        first.onPrepared?.invoke()
        first.onError?.invoke()
        first.onCompletion?.invoke()
        assertEquals(0, first.started)
        assertEquals(1, first.released)
        assertEquals(0, second.released)
        assertEquals("rec-2", controller.playingId)

        second.onPrepared?.invoke()
        assertEquals(1, second.started)

        // Disposal stops and releases second.
        controller.stop()
        assertEquals(1, second.stopped)
        assertEquals(1, second.released)
        assertNull(controller.playingId)
        assertNull(uiPlayingId)
    }

    @Test
    fun `async error releases without calling stop and clears playing state`() {
        val created = mutableListOf<FakePlayer>()
        var uiPlayingId: String? = null
        val controller = RecordingPlaybackController(
            createPlayer = { FakePlayer("p${created.size + 1}").also { created.add(it) } },
            prepareAsync = { player, _, onPrepared, onCompletion, onError ->
                player.onPrepared = onPrepared
                player.onCompletion = onCompletion
                player.onError = onError
            },
            startPlayer = { it.started++ },
            stopPlayer = { it.stopped++ },
            releasePlayer = { it.released++ },
            onPlayingIdChanged = { uiPlayingId = it },
        )

        controller.toggle("rec-1", "/tmp/rec1.m4a")
        created[0].onError?.invoke()
        assertEquals(0, created[0].stopped)
        assertEquals(1, created[0].released)
        assertNull(controller.playingId)
        assertNull(uiPlayingId)
    }
}
