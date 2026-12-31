// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.content.Intent
import app.nectarlink.android.elevated.AppDisplay
import app.nectarlink.android.elevated.ElevatedDisplayStream
import app.nectarlink.core.MirrorEndReason
import app.nectarlink.core.MirrorOptions
import app.nectarlink.core.MirrorSendResult
import app.nectarlink.core.MirrorStream
import app.nectarlink.core.NoHandle
import app.nectarlink.core.VideoPacketKind
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.InputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger

/** What a PC saw until its connection was lost comes back without a question, unless somebody here ended it (#1877). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class LostViewsTest {
    private val app = RuntimeEnvironment.getApplication()

    // The views are kept for the whole process: each test has a PC of its own.
    private val pc = "pc-${PCS.incrementAndGet()}"
    private val maps = LostViews.View(1u, "maps")

    private fun stops(view: LostViews.View) = ShareStops.count(pc, view.sight)

    private fun comesBack(view: LostViews.View, open: Boolean = false) = LostViews.comesBack(app, pc, view, open)

    @After
    fun over() {
        windows.closeAll()
        MirrorAsk.set(app, pc, false)
    }

    @Test
    fun `only what the PC saw, and only for a minute`() {
        LostViews.add(pc, maps, stops(maps), now = 1_000)
        assertTrue(LostViews.holds(pc, maps, now = 1_000 + LostViews.KEEP_MS - 1))
        assertFalse(LostViews.holds(pc, maps, now = 1_000 + LostViews.KEEP_MS))
        assertFalse("another PC", LostViews.holds("other", maps, now = 2_000))
        assertFalse("the screen", LostViews.holds(pc, LostViews.SCREEN, now = 2_000))
        assertFalse("another app", LostViews.holds(pc, maps.copy(app = "notes"), now = 2_000))
        assertFalse("another profile's", LostViews.holds(pc, maps.copy(userId = 10), now = 2_000))
        assertFalse("another window", LostViews.holds(pc, maps.copy(session = 2u), now = 2_000))
    }

    @Test
    fun `a stop on the phone counts, before the loss and after it`() {
        val before = stops(LostViews.SCREEN)
        ShareStops.stop(ScreenYes.Sight.SCREEN, pc)
        LostViews.add(pc, LostViews.SCREEN, before)
        assertFalse(comesBack(LostViews.SCREEN))

        LostViews.add(pc, LostViews.SCREEN, stops(LostViews.SCREEN))
        assertTrue(comesBack(LostViews.SCREEN))
        // Stop with nothing shared any more, for whichever PC.
        MirrorService.stopCurrent()
        assertFalse(comesBack(LostViews.SCREEN))
    }

    @Test
    fun `a connection ended on the phone brings nothing back`() {
        LostViews.add(pc, LostViews.SCREEN, stops(LostViews.SCREEN))
        LostViews.add(pc, maps, stops(maps))
        ShareStops.stopAll(pc)
        assertFalse(comesBack(LostViews.SCREEN))
        assertFalse(comesBack(maps))
    }

    @Test
    fun `a PC that has to ask comes back only under a yes that still holds`() {
        MirrorAsk.set(app, pc, true)
        LostViews.add(pc, LostViews.SCREEN, stops(LostViews.SCREEN))
        assertFalse(comesBack(LostViews.SCREEN))
        assertFalse("nor to what's still open here", comesBack(LostViews.SCREEN, open = true))
        ScreenYes.give(pc)
        assertTrue(comesBack(LostViews.SCREEN))
        ScreenYes.takeBack(pc)
        assertFalse(comesBack(LostViews.SCREEN))
    }

    @Test
    fun `a screen that was ended here doesn't come back`() {
        val back = MirrorEndReason.entries.filter { MirrorService.mayComeBack(it) }
        assertEquals(listOf(MirrorEndReason.STOPPED, MirrorEndReason.STOPPED_BY_VIEWER), back)
        assertFalse(MirrorService.mayComeBack(null))
    }

    // ---- App windows ----

    private class ToPc : MirrorStream(NoHandle) {
        val pictures = AtomicInteger()

        override fun send(kind: VideoPacketKind, timeUs: ULong, data: ByteArray): MirrorSendResult {
            pictures.incrementAndGet()
            return MirrorSendResult.QUEUED
        }

        override fun end() = Unit
        override fun endBecause(reason: MirrorEndReason) = Unit
    }

    /** A helper's stream with one picture, or none when the phone has the app in front, open until it's closed. */
    private class FromHelper(private val shows: Boolean) : ElevatedDisplayStream {
        private val closed = CountDownLatch(1)
        private val picture: InputStream = ByteArrayOutputStream().also {
            DataOutputStream(it).apply {
                writeInt(10)
                writeByte(AppDisplay.KIND_KEYFRAME)
                writeLong(5)
                writeByte(1)
            }
        }.toByteArray().inputStream()

        override val inputStream: InputStream = object : InputStream() {
            override fun read(): Int {
                val next = if (shows) picture.read() else -1
                if (next < 0 && shows) closed.await()
                return next
            }

            override fun read(b: ByteArray, off: Int, len: Int): Int {
                val count = if (shows) picture.read(b, off, len) else -1
                if (count < 0 && shows) closed.await()
                return count
            }
        }

        override fun requestKeyframe() = Unit
        override fun resize(width: Int, height: Int, dpi: Int) = Unit
        override fun close() = closed.countDown()
    }

    private val toPc = ToPc()
    private val opened = java.util.Collections.synchronizedList(mutableListOf<Pair<UInt, ULong?>>())
    private val told = java.util.Collections.synchronizedList(mutableListOf<String>())
    @Volatile private var inFront = false
    private val windows by lazy {
        AppWindows(
            app,
            CoroutineScope(Dispatchers.Unconfined),
            open = { _, session, run -> toPc.also { opened += session to run } },
            ended = { _, session, _, why -> told += "$session:$why" },
            nameOf = { "Studio" },
        ).apply {
            launch = { _, _, _, _, unlessShown -> FromHelper(shows = !(inFront && unlessShown)) }
        }
    }

    private fun openMaps(byItself: Boolean, run: ULong? = null) = windows.open(
        pc,
        MirrorOptions(
            maxSize = 1920u, fps = 60u, bitrate = 8_000_000u, audio = false, session = 1u, app = "maps", stayAwake = false,
            screenOff = false, soundOnly = false, appUser = null, noPrompt = byItself, notificationKey = null, continueOpen = false,
            run = run,
        ),
        stops(maps),
        unlessInFront = byItself,
    )

    private fun until(what: String, holds: () -> Boolean) {
        val end = System.nanoTime() + 10_000_000_000L
        while (!holds()) {
            assertTrue(what, System.nanoTime() < end)
            Thread.sleep(10)
        }
    }

    @Test
    fun `an app window whose connection went comes back`() {
        assertFalse("never seen", comesBack(maps))
        assertTrue(openMaps(byItself = false))
        until("a picture") { toPc.pictures.get() == 1 }
        until("it counts as seen") { windows.shows(pc, maps) }
        // The core closes it so when the connection is gone.
        windows.close(pc, 1u)
        assertFalse(windows.shows(pc, maps))
        assertTrue(comesBack(maps))
        assertTrue(openMaps(byItself = true))
        until("its app is back") { toPc.pictures.get() == 2 }
        assertTrue(told.isEmpty())
    }

    @Test
    fun `Close all on the phone is for good`() {
        assertTrue(openMaps(byItself = false))
        until("a picture") { toPc.pictures.get() == 1 }
        AppWindows.CloseReceiver().onReceive(app, Intent())
        assertFalse(windows.shows(pc, maps))
        assertFalse(comesBack(maps))
    }

    @Test
    fun `a window that started over outlives the stop of the one before, and comes back under a new number`() {
        assertTrue(openMaps(byItself = false, run = 5u))
        until("a picture") { toPc.pictures.get() == 1 }
        until("it counts as seen") { windows.shows(pc, maps) }
        windows.close(pc, 1u, 4u)
        assertTrue("that was for an earlier one", windows.shows(pc, maps))
        windows.close(pc, 1u, 5u)
        assertFalse(windows.shows(pc, maps))
        // The same window and app: the number says nothing about what the PC may see again.
        assertTrue(comesBack(maps))
        assertTrue(openMaps(byItself = true, run = 6u))
        until("its app is back") { toPc.pictures.get() == 2 }
        assertEquals(listOf(1u to 5uL, 1u to 6uL), opened.toList())
        // A lost connection has no number: it ends whatever is on.
        until("it counts as seen again") { windows.shows(pc, maps) }
        windows.close(pc, 1u)
        assertFalse(windows.shows(pc, maps))
    }

    @Test
    fun `an app in front on the phone stays there, and the PC hears it at once`() {
        inFront = true
        assertTrue(openMaps(byItself = true))
        until("the PC is told") { told.isNotEmpty() }
        assertEquals(listOf("1:"), told.toList())
        assertEquals(0, toPc.pictures.get())
    }

    private companion object {
        val PCS = AtomicInteger()
    }
}
