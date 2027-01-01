// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import app.nectarlink.core.MediaAction
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

// A player that drops another app's controls gets media keys (#1842), and no
// player gets a command twice that would do something twice.
class PlayerCommandsTest {
    private var clock = 10_000L
    private val tasks = mutableListOf<Pair<Long, () -> Unit>>()
    private val commands = PlayerCommands { delay, task -> tasks += clock + delay to task }

    /** Lets time pass, with what falls due in it. */
    private fun pass(ms: Long) {
        val end = clock + ms
        while (true) {
            val next = tasks.filter { it.first <= end }.minByOrNull { it.first } ?: break
            tasks.remove(next)
            clock = maxOf(clock, next.first)
            next.second()
        }
        clock = end
    }

    private inner class Fake(
        override val app: String = "music",
        var controls: Boolean = true,
        var keys: Boolean = true,
        /** How long it takes to do what it's told. */
        var slowMs: Long = 100,
        playing: Boolean = false,
        /** Whether it has a state at all. */
        val shows: Boolean = true,
        override val remote: Boolean = false,
    ) : PlayerCommands.Player {
        val got = mutableListOf<String>()
        var track = 1
        var playing = playing
            private set
        private var position = 60_000L
        private var positionAt = clock

        override fun now(withTrack: Boolean) = if (!shows) null else PlayerCommands.Seen(
            playing = playing,
            state = if (playing) 3 else 2,
            track = if (withTrack) "$track" else null,
            queueItem = -1,
            positionMs = livePosition(),
            speed = 1f,
            atMs = clock,
        )

        private fun livePosition() = position + if (playing) clock - positionAt else 0L

        override fun control(action: MediaAction, position: Long?) {
            got += "control $action" + (position?.let { " $it" } ?: "")
            if (controls) act(action)
        }

        override fun key(action: MediaAction) {
            got += "key $action"
            if (keys) act(action)
        }

        private fun act(action: MediaAction) {
            tasks += clock + slowMs to { does(action) }
        }

        /** Also what someone does on the phone itself. */
        fun does(action: MediaAction) {
            when (action) {
                MediaAction.PLAY, MediaAction.PAUSE -> {
                    position = livePosition()
                    positionAt = clock
                    playing = action == MediaAction.PLAY
                }
                MediaAction.NEXT -> { track++; moveTo(0) }
                MediaAction.PREVIOUS -> { if (track > 1) track--; moveTo(0) }
                MediaAction.SEEK -> Unit
            }
            commands.changed(this)
        }

        private fun moveTo(ms: Long) {
            position = ms
            positionAt = clock
        }

        fun press(action: MediaAction, position: Long? = null) = commands.send(this, this, action, position)
    }

    private fun deaf(playing: Boolean = false) = Fake(controls = false, playing = playing)

    @Test
    fun `a player that listens gets each command once, by its controls`() {
        val p = Fake()
        for (action in listOf(MediaAction.PLAY, MediaAction.NEXT, MediaAction.PREVIOUS, MediaAction.PAUSE)) {
            p.press(action)
            pass(5_000)
        }
        assertEquals(listOf("control PLAY", "control NEXT", "control PREVIOUS", "control PAUSE"), p.got)
    }

    @Test
    fun `play and pause go as a key when the controls do nothing`() {
        val p = deaf()
        p.press(MediaAction.PLAY)
        pass(PlayerCommands.REACT_MS - 1)
        assertEquals(listOf("control PLAY"), p.got)
        pass(5_000)
        assertEquals(listOf("control PLAY", "key PLAY"), p.got)
        assertTrue(p.playing)
    }

    @Test
    fun `once keys worked, that app gets only keys`() {
        val p = deaf(playing = true)
        p.press(MediaAction.PAUSE)
        pass(5_000)
        p.got.clear()
        p.press(MediaAction.NEXT)
        pass(5_000)
        p.press(MediaAction.PLAY)
        pass(5_000)
        assertEquals(listOf("key NEXT", "key PLAY"), p.got)
        assertEquals(2, p.track)
        // Another app's player isn't affected.
        val other = Fake(app = "radio")
        other.press(MediaAction.PLAY)
        assertEquals(listOf("control PLAY"), other.got)
    }

    @Test
    fun `a slow player ends as asked`() {
        val p = Fake(slowMs = PlayerCommands.REACT_MS + 300, playing = true)
        p.press(MediaAction.PAUSE)
        pass(10_000)
        assertEquals(listOf("control PAUSE", "key PAUSE"), p.got)
        assertFalse(p.playing)
    }

    @Test
    fun `a slow player skips once`() {
        val p = Fake(slowMs = PlayerCommands.REACT_MS + 2_000, playing = true)
        p.press(MediaAction.NEXT)
        pass(10_000)
        assertEquals(listOf("control NEXT"), p.got)
        assertEquals(2, p.track)
    }

    @Test
    fun `an ignored skip isn't sent again, and the next press goes as a key`() {
        val p = deaf(playing = true)
        p.press(MediaAction.NEXT)
        pass(5_000)
        assertEquals(listOf("control NEXT"), p.got)
        p.press(MediaAction.NEXT)
        pass(5_000)
        p.press(MediaAction.PREVIOUS)
        pass(5_000)
        assertEquals(listOf("control NEXT", "key NEXT", "key PREVIOUS"), p.got)
        assertEquals(1, p.track)
    }

    @Test
    fun `a skip that neither way does goes back to the controls`() {
        val p = Fake(controls = false, keys = false, playing = true)
        repeat(3) {
            p.press(MediaAction.NEXT)
            pass(5_000)
        }
        assertEquals(listOf("control NEXT", "key NEXT", "control NEXT"), p.got)
    }

    @Test
    fun `the end of the list doesn't change how a player is reached`() {
        val p = Fake()
        p.press(MediaAction.PLAY)
        pass(5_000)
        p.controls = false
        p.press(MediaAction.NEXT)
        pass(5_000)
        p.controls = true
        p.press(MediaAction.PREVIOUS)
        assertEquals(listOf("control PLAY", "control NEXT", "control PREVIOUS"), p.got)
    }

    @Test
    fun `previous that starts the same track again is an answer`() {
        val p = Fake(playing = true)
        p.press(MediaAction.PREVIOUS)
        pass(5_000)
        p.press(MediaAction.PREVIOUS)
        assertEquals(1, p.track)
        assertEquals(listOf("control PREVIOUS", "control PREVIOUS"), p.got)
    }

    @Test
    fun `playing on isn't an answer to a skip`() {
        val p = deaf(playing = true)
        p.press(MediaAction.NEXT)
        // It reports its position as it plays.
        repeat(10) {
            pass(100)
            commands.changed(p)
        }
        pass(5_000)
        p.press(MediaAction.NEXT)
        assertEquals("key NEXT", p.got.last())
    }

    @Test
    fun `nothing is tried twice when neither way works`() {
        val p = Fake(controls = false, keys = false)
        p.press(MediaAction.PLAY)
        pass(60_000)
        assertEquals(listOf("control PLAY", "key PLAY"), p.got)
        p.press(MediaAction.PLAY)
        assertEquals("control PLAY", p.got.last())
    }

    @Test
    fun `an app that takes controls again gets them again`() {
        val p = deaf()
        p.press(MediaAction.PLAY)
        pass(5_000)
        p.controls = true
        p.keys = false
        p.got.clear()
        p.press(MediaAction.PAUSE)
        pass(5_000)
        p.press(MediaAction.PLAY)
        pass(5_000)
        assertEquals(listOf("key PAUSE", "control PAUSE", "control PLAY"), p.got)
    }

    @Test
    fun `what someone did on the phone meanwhile stays`() {
        val p = deaf()
        p.press(MediaAction.PLAY)
        pass(500)
        p.does(MediaAction.PLAY)
        p.does(MediaAction.PAUSE)
        pass(5_000)
        assertEquals(listOf("control PLAY"), p.got)
        assertFalse(p.playing)
    }

    @Test
    fun `a newer command takes the older one's place`() {
        val p = deaf(playing = true)
        p.press(MediaAction.PAUSE)
        pass(500)
        p.press(MediaAction.PLAY)
        pass(5_000)
        assertEquals(listOf("control PAUSE", "control PLAY"), p.got)
        assertTrue(p.playing)
    }

    @Test
    fun `pressing again and again doesn't put the key off`() {
        val p = deaf(playing = true)
        repeat(3) {
            p.press(MediaAction.PAUSE)
            pass(PlayerCommands.REACT_MS / 3)
        }
        assertEquals(1, p.got.count { it == "key PAUSE" })
        pass(5_000)
        assertFalse(p.playing)
        assertEquals(1, p.got.count { it == "key PAUSE" })
    }

    @Test
    fun `what is so already needs no key`() {
        val p = Fake(playing = true)
        p.press(MediaAction.PLAY)
        pass(5_000)
        assertEquals(listOf("control PLAY"), p.got)
    }

    @Test
    fun `a player without a state gets the controls only`() {
        val p = Fake(controls = false, shows = false)
        p.press(MediaAction.PLAY)
        p.press(MediaAction.NEXT)
        pass(5_000)
        assertEquals(listOf("control PLAY", "control NEXT"), p.got)
    }

    @Test
    fun `seeking only goes to the controls`() {
        val p = deaf()
        p.press(MediaAction.PLAY)
        pass(5_000)
        p.got.clear()
        p.press(MediaAction.SEEK, 42_000)
        pass(5_000)
        assertEquals(listOf("control SEEK 42000"), p.got)
    }

    // A music app that plays on the PC took a second play, sent while the
    // first still loaded, as a pause (#1909).
    @Test
    fun `a player that plays on another device gets play and pause once`() {
        for (action in listOf(MediaAction.PLAY, MediaAction.PAUSE)) {
            val p = Fake(
                app = "remote $action",
                slowMs = PlayerCommands.REACT_MS + 2_000,
                playing = action == MediaAction.PAUSE,
                remote = true,
            )
            p.press(action)
            pass(10_000)
            assertEquals(listOf("control $action"), p.got)
            assertEquals(action == MediaAction.PLAY, p.playing)
        }
    }

    @Test
    fun `one on another device that ignores the controls gets the next press as a key`() {
        val p = Fake(controls = false, remote = true)
        p.press(MediaAction.PLAY)
        pass(5_000)
        assertFalse(p.playing)
        p.press(MediaAction.PLAY)
        pass(5_000)
        assertTrue(p.playing)
        p.press(MediaAction.PAUSE)
        pass(5_000)
        assertEquals(listOf("control PLAY", "key PLAY", "key PAUSE"), p.got)
    }

    @Test
    fun `two players wait on their own`() {
        val music = deaf(playing = true)
        val radio = Fake(app = "radio", playing = true)
        music.press(MediaAction.PAUSE)
        radio.press(MediaAction.PAUSE)
        pass(5_000)
        assertEquals(listOf("control PAUSE", "key PAUSE"), music.got)
        assertEquals(listOf("control PAUSE"), radio.got)
    }

    @Test
    fun `nothing is sent after sharing stopped`() {
        val p = deaf()
        p.press(MediaAction.PLAY)
        commands.stop()
        pass(5_000)
        assertEquals(listOf("control PLAY"), p.got)
    }
}
