// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.watch

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FileWatchSessionTest {
    @Test
    fun `a video paused by hand stays paused when the app comes back`() {
        val events = mutableListOf<String>()
        val playback = LocalPlayback()
        fun prepared(at: Long) = playback.begin(at, { events += "seek:$it" }, { events += "start" })

        prepared(0L)
        assertTrue(playback.playing)
        playback.markPausedForTest()
        prepared(42_000L)
        assertFalse(playback.playing)
        assertEquals(listOf("start", "seek:42000"), events)
    }

    @Test
    fun `surfaceDestroyed while playing detaches synchronously and disposes once source-first`() {
        val surface = Any()
        val events = mutableListOf<String>()
        var savedResume: Long? = null
        val session = WatchPlayerSession(
            surface = surface,
            readPositionMs = { 42_000L },
            pausePlayer = { events.add("pause") },
            clearSurface = { events.add("clearSurface") },
            closeSource = { events.add("closeSource") },
            stopPlayer = { events.add("stop") },
            releasePlayer = { events.add("release") },
            onDetachPrepared = { pos ->
                savedResume = pos
                events.add("detachPrepared:$pos")
            },
        )

        assertTrue(session.markPrepared())
        session.detachSurface(surface)
        assertEquals(42_000L, savedResume)
        assertEquals(listOf("detachPrepared:42000", "pause", "closeSource", "clearSurface"), events)

        session.dispose()
        session.dispose()
        assertEquals(
            listOf("detachPrepared:42000", "pause", "closeSource", "clearSurface", "closeSource", "stop", "release"),
            events,
        )
    }

    @Test
    fun `rotation while preparing detaches surface, ignores late prepare, and releases without stop`() {
        val surface = Any()
        val events = mutableListOf<String>()
        val session = WatchPlayerSession(
            surface = surface,
            readPositionMs = { 10_000L },
            pausePlayer = { events.add("pause") },
            clearSurface = { events.add("clearSurface") },
            closeSource = { events.add("closeSource") },
            stopPlayer = { events.add("stop") },
            releasePlayer = { events.add("release") },
            onDetachPrepared = { events.add("detachPrepared:$it") },
        )

        session.detachSurface(surface)
        assertTrue(session.detached)
        assertFalse(session.markPrepared())
        assertEquals(listOf("closeSource", "clearSurface"), events)

        session.dispose()
        assertEquals(listOf("closeSource", "clearSurface", "closeSource", "release"), events)
    }

    @Test
    fun `direct dispose closes source before clearing surface and stops prepared player`() {
        val surface = Any()
        val events = mutableListOf<String>()
        val session = WatchPlayerSession(
            surface = surface,
            readPositionMs = { 12_345L },
            pausePlayer = { events.add("pause") },
            clearSurface = { events.add("clearSurface") },
            closeSource = { events.add("closeSource") },
            stopPlayer = { events.add("stop") },
            releasePlayer = { events.add("release") },
            onDetachPrepared = { events.add("detachPrepared:$it") },
        )

        assertTrue(session.markPrepared())
        session.dispose()
        assertEquals(listOf("detachPrepared:12345", "closeSource", "clearSurface", "stop", "release"), events)
    }

    @Test
    fun `the player is stopped and released in the background, after its source let go`() {
        val events = mutableListOf<String>()
        val later = mutableListOf<() -> Unit>()
        val session = WatchPlayerSession(
            surface = Any(),
            readPositionMs = { null },
            pausePlayer = {},
            clearSurface = {},
            closeSource = { events.add("closeSource") },
            stopPlayer = { events.add("stop") },
            releasePlayer = { events.add("release") },
            onDetachPrepared = {},
            inBackground = { later += it },
        )
        assertTrue(session.markPrepared())
        session.dispose()
        assertEquals(listOf("closeSource"), events)
        later.single()()
        assertEquals(listOf("closeSource", "stop", "release"), events)
    }

    @Test
    fun `mismatched surface destruction does not detach a newer player`() {
        val activeSurface = Any()
        val oldSurface = Any()
        val events = mutableListOf<String>()
        val session = WatchPlayerSession(
            surface = activeSurface,
            readPositionMs = { null },
            pausePlayer = { events.add("pause") },
            clearSurface = { events.add("clearSurface") },
            closeSource = { events.add("closeSource") },
            stopPlayer = { events.add("stop") },
            releasePlayer = { events.add("release") },
            onDetachPrepared = { events.add("detachPrepared") },
        )

        session.detachSurface(oldSurface)
        assertFalse(session.detached)
        assertTrue(events.isEmpty())
    }
}
