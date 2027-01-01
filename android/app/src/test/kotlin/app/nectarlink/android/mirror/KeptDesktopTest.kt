// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.content.Intent
import app.nectarlink.android.elevated.AppDisplay
import app.nectarlink.android.elevated.DesktopMode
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
import java.util.Collections
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.atomic.AtomicInteger

/** The phone's desktop keeps its apps through a lost connection, and its PC goes on with them. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class KeptDesktopTest {
    private val app = RuntimeEnvironment.getApplication()
    private val pc = "desktop-pc-${PCS.incrementAndGet()}"

    private class ToPc : MirrorStream(NoHandle) {
        val got: MutableList<VideoPacketKind> = Collections.synchronizedList(mutableListOf())
        @Volatile var gone = false

        override fun send(kind: VideoPacketKind, timeUs: ULong, data: ByteArray): MirrorSendResult {
            if (gone) return MirrorSendResult.CLOSED
            got += kind
            return MirrorSendResult.QUEUED
        }

        override fun end() {
            gone = true
        }

        override fun endBecause(reason: MirrorEndReason) = end()
    }

    /** A desktop's helper: a keyframe whenever it's asked for one, until it's closed. */
    private class FromHelper : ElevatedDisplayStream {
        private val bytes = LinkedBlockingQueue<Int>()
        @Volatile var closed = false

        /** How long closing takes, after its pictures have ended. */
        @Volatile var closesForMs = 0L

        init {
            picture(AppDisplay.KIND_KEYFRAME)
        }

        fun picture(kind: Int) = ByteArrayOutputStream().also {
            DataOutputStream(it).apply {
                writeInt(10)
                writeByte(kind)
                writeLong(5)
                writeByte(1)
            }
        }.toByteArray().forEach { bytes.put(it.toInt() and 0xff) }

        override val inputStream: InputStream = object : InputStream() {
            override fun read(): Int = bytes.take().also { if (it == END) bytes.put(END) }

            // What's there, so a buffer doesn't wait for more.
            override fun read(b: ByteArray, off: Int, len: Int): Int {
                val first = read()
                if (first == END) return END
                b[off] = first.toByte()
                return 1
            }
        }

        override fun requestKeyframe() = picture(AppDisplay.KIND_KEYFRAME)
        override fun resize(width: Int, height: Int, dpi: Int) = Unit
        override fun close() {
            closed = true
            bytes.put(END)
            Thread.sleep(closesForMs)
        }

        private companion object {
            const val END = -1
        }
    }

    private val streams: MutableList<ToPc> = Collections.synchronizedList(mutableListOf())
    private val helpers: MutableList<FromHelper> = Collections.synchronizedList(mutableListOf())
    private val told: MutableList<String> = Collections.synchronizedList(mutableListOf())
    private val windows by lazy {
        AppWindows(
            app,
            CoroutineScope(Dispatchers.Unconfined),
            open = { _, _, _ -> ToPc().also { streams += it } },
            ended = { _, _, _, why -> told += why },
            nameOf = { "Studio" },
        ).apply {
            launch = { _, _, _, _, _ -> FromHelper().also { helpers += it } }
            keepLookMs = 20
        }
    }

    @After
    fun over() = windows.closeAll()

    private fun open(byItself: Boolean, run: ULong) = windows.open(
        pc,
        MirrorOptions(
            maxSize = 1920u, fps = 60u, bitrate = 8_000_000u, audio = false, session = 1u, app = DesktopMode.APP,
            stayAwake = false, screenOff = false, soundOnly = false, appUser = null, noPrompt = byItself,
            notificationKey = null, continueOpen = false, run = run,
        ),
        ShareStops.count(pc, ScreenYes.Sight.APP_WINDOWS),
        unlessInFront = byItself,
    )

    private fun until(what: String, holds: () -> Boolean) {
        val end = System.nanoTime() + 10_000_000_000L
        while (!holds()) {
            assertTrue(what, System.nanoTime() < end)
            Thread.sleep(10)
        }
    }

    private fun showsDesktop() {
        assertTrue(open(byItself = false, run = 5u))
        until("a picture") { streams.singleOrNull()?.got?.isNotEmpty() == true }
        until("it counts as seen") { windows.hasOpen(pc) }
    }

    private fun losesConnection() {
        streams.last().gone = true
        windows.close(pc, 1u)
        until("nobody sees it") { !windows.hasOpen(pc) }
    }

    @Test
    fun `its PC goes on with the apps it had`() {
        showsDesktop()
        losesConnection()
        assertFalse("the apps stay", helpers.single().closed)
        assertEquals("no input meanwhile", null, windows.displayOf(pc, 1u))
        // Old pictures the PC couldn't use.
        helpers.single().picture(AppDisplay.KIND_FRAME)

        assertTrue(open(byItself = true, run = 6u))
        until("a picture in the new stream") { streams.size == 2 && streams[1].got.isNotEmpty() }
        assertEquals("nothing before a keyframe", VideoPacketKind.KEYFRAME, streams[1].got.first())
        assertEquals("the same desktop", 1, helpers.size)
        until("it's seen again") { windows.hasOpen(pc) }

        // Its number is the new one, and a stop for that closes it.
        windows.close(pc, 1u, 5u)
        assertFalse(helpers.single().closed)
        windows.close(pc, 1u, 6u)
        assertTrue(helpers.single().closed)
        assertTrue(told.isEmpty())
    }

    @Test
    fun `the PC that closes it isn't told that it closed by itself`() {
        showsDesktop()
        // Its pictures end well before the window is off the list.
        helpers.single().closesForMs = 500
        windows.close(pc, 1u, 5u)
        until("its stream is over") { streams.single().gone }
        assertTrue("$told", told.isEmpty())
    }

    @Test
    fun `a PC that's back before the phone noticed takes it up too`() {
        showsDesktop()
        assertTrue(open(byItself = true, run = 6u))
        until("the new stream has it") { streams.size == 2 && streams[1].got.isNotEmpty() }
        assertTrue("the old one is over", streams[0].gone)
        assertEquals(1, helpers.size)
    }

    @Test
    fun `closed on the PC it closes, and doesn't come back empty`() {
        showsDesktop()
        streams.last().gone = true
        windows.close(pc, 1u, 5u)
        until("the apps close") { helpers.single().closed }
        assertFalse(open(byItself = true, run = 6u))
        assertEquals(1, helpers.size)
        assertTrue("by hand there's a new one", open(byItself = false, run = 7u))
        assertEquals(2, helpers.size)
    }

    @Test
    fun `Close all and a connection ended on the phone end the wait`() {
        showsDesktop()
        losesConnection()
        AppWindows.CloseReceiver().onReceive(app, Intent())
        assertTrue(helpers.single().closed)

        assertTrue(open(byItself = false, run = 7u))
        until("another one") { streams.size == 2 && streams[1].got.isNotEmpty() }
        losesConnection()
        ShareStops.stopAll(pc)
        until("it doesn't wait on") { helpers[1].closed }
    }

    /** The PC's switch, unpairing, moving away, Disconnect and Quit all count as a stop. */
    @Test
    fun `a stop is heard at once, not at the next look`() {
        windows.keepLookMs = 600_000
        showsDesktop()
        losesConnection()
        ShareStops.stopAll("another-pc")
        Thread.sleep(200)
        assertFalse("another PC's", helpers.single().closed)
        ShareStops.stopAll(pc)
        until("it ends") { helpers.single().closed }
        assertFalse(open(byItself = true, run = 6u))
    }

    @Test
    fun `one that isn't allowed any more as its stream ends doesn't begin to wait`() {
        windows.keepLookMs = 600_000
        showsDesktop()
        ShareStops.stopAll(pc)
        streams.last().gone = true
        windows.close(pc, 1u)
        until("it ends") { helpers.single().closed }
    }

    @Test
    fun `Stop for the screen ends the desktop that waits for that PC`() {
        windows.keepLookMs = 600_000
        showsDesktop()
        losesConnection()
        MirrorService.viewEnds(app, "another-pc", MirrorEndReason.STOPPED_HERE)
        assertFalse(helpers.single().closed)
        MirrorService.viewEnds(app, pc, MirrorEndReason.STOPPED_HERE)
        assertTrue(helpers.single().closed)
    }

    @Test
    fun `when its helper goes, the PC hears that the apps are closed`() {
        showsDesktop()
        helpers.single().close()
        until("the PC is told") { told.isNotEmpty() }
        assertEquals(listOf(DesktopMode.CLOSED), told.toList())
        assertEquals("no empty one in its place", 1, helpers.size)
    }

    private companion object {
        val PCS = AtomicInteger()
    }
}
