// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Activity
import android.app.Application
import android.content.Intent
import android.media.AudioManager
import android.os.SystemClock
import app.nectarlink.android.elevated.AppDisplay
import app.nectarlink.android.elevated.ElevatedDisplayStream
import app.nectarlink.android.mirror.CableReturn.Look
import app.nectarlink.android.mirror.CableReturn.Step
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
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowLooper
import org.robolectric.shadows.ShadowSystemClock
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.InputStream
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger

/** What a helper on the cable showed a PC goes on through another one, unless somebody ended it (#1877). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class CableReturnTest {
    private val app = RuntimeEnvironment.getApplication()
    private val helperThen = CableReturn.cableHelper
    private val lookThen = CableReturn.look
    private val tellPc = MirrorConsentActivity.onRefused

    private val gone = Look(sameHelper = false, runs = false, mayStart = false)
    private val starting = gone.copy(mayStart = true)
    private val back = gone.copy(runs = true)

    @Before
    fun aPcThatHasToAskAndMay() {
        CableReturn.cableHelper = { 1L }
        MirrorConsentActivity.onRefused = { _, _ -> }
        MirrorAsk.set(app, PC, true)
        ScreenYes.give(PC)
    }

    @After
    fun over() {
        windows.closeAll()
        CableReturn.cableHelper = helperThen
        CableReturn.look = lookThen
        MirrorConsentActivity.onRefused = tellPc
        MirrorAsk.set(app, PC, false)
    }

    @Test
    fun `it waits only for what can come`() {
        fun step(goneMs: Long, look: Look, wanted: Boolean = true) = CableReturn.step(goneMs, wanted, look)
        assertEquals(Step.Open, step(3_000, back))
        assertEquals(Step.Wait, step(3_000, starting))
        assertEquals("not for good", Step.GiveUp, step(CableReturn.MAX_MS, starting))
        // Android says a moment later that the cable is out; then there's no way left.
        assertEquals(Step.Wait, step(100, gone))
        assertEquals(Step.GiveUp, step(CableReturn.SETTLE_MS, gone))
        // The helper ends a moment after its picture. One that runs on had only this picture end.
        val same = Look(sameHelper = true, runs = true, mayStart = true)
        assertEquals(Step.Wait, step(100, same))
        assertEquals(Step.GiveUp, step(CableReturn.SETTLE_MS, same))
        for (look in listOf(back, starting, same)) assertEquals(Step.GiveUp, step(0, look, wanted = false))
    }

    /** A PC's stream that counts its pictures. */
    private class ToPc : MirrorStream(NoHandle) {
        val pictures = AtomicInteger()
        val ended = CountDownLatch(1)
        @Volatile var why: MirrorEndReason? = null

        override fun send(kind: VideoPacketKind, timeUs: ULong, data: ByteArray): MirrorSendResult {
            pictures.incrementAndGet()
            return MirrorSendResult.QUEUED
        }

        override fun end() = ended.countDown()

        override fun endBecause(reason: MirrorEndReason) {
            why = why ?: reason
            ended.countDown()
        }
    }

    /** A helper's stream with one picture. It ends after that, or with [stays] once it's closed. */
    private class FromHelper(private val stays: Boolean) : ElevatedDisplayStream {
        val closed = CountDownLatch(1)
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
                val next = picture.read()
                if (next < 0 && stays) closed.await()
                return next
            }

            // What's there, so a buffer doesn't wait for more.
            override fun read(b: ByteArray, off: Int, len: Int): Int {
                val count = picture.read(b, off, len)
                if (count < 0 && stays) closed.await()
                return count
            }
        }

        override fun requestKeyframe() = Unit
        override fun resize(width: Int, height: Int, dpi: Int) = Unit
        override fun close() = closed.countDown()
    }

    /** A helper that opened nothing. */
    private class OpenedNothing : ElevatedDisplayStream {
        override val inputStream: InputStream = ByteArray(0).inputStream()
        override fun requestKeyframe() = Unit
        override fun resize(width: Int, height: Int, dpi: Int) = Unit
        override fun close() = Unit
    }

    private val toPc = ToPc()
    private val launches = AtomicInteger()
    private var cablePulls = 1
    /** Whether each start was told to leave the app alone while the phone shows it. */
    private val unlessInFront = java.util.Collections.synchronizedList(mutableListOf<Boolean>())
    /** What the app's next start gives: a helper that finds it in front on the phone ends at once. */
    @Volatile private var inFront = false
    private val windows by lazy {
        AppWindows(app, CoroutineScope(Dispatchers.Unconfined), open = { _, _, _ -> toPc }, ended = { _, _, _, _ -> }, nameOf = { "Studio" }).apply {
            launch = { _, _, _, _, unlessShown ->
                unlessInFront += unlessShown
                val stays = launches.incrementAndGet() > cablePulls
                if (inFront && unlessShown) OpenedNothing() else FromHelper(stays)
            }
        }
    }

    private fun openMaps() = windows.open(
        PC,
        MirrorOptions(
            maxSize = 1920u, fps = 60u, bitrate = 8_000_000u, audio = false, session = 1u, app = "maps", stayAwake = false,
            screenOff = false, soundOnly = false, appUser = null, noPrompt = false, notificationKey = null, continueOpen = false,
        ),
        ShareStops.count(PC, ScreenYes.Sight.APP_WINDOWS),
    )

    private fun until(what: String, holds: () -> Boolean) {
        val end = System.nanoTime() + 10_000_000_000L
        while (!holds()) {
            assertTrue(what, System.nanoTime() < end)
            Thread.sleep(10)
        }
    }

    @Test
    fun `an app window goes on in the stream it has`() {
        val looks = AtomicInteger()
        CableReturn.look = { _, _ -> if (looks.incrementAndGet() < 3) starting else back }
        assertTrue(openMaps())
        until("its app opens again") { toPc.pictures.get() == 2 }
        assertEquals(2, launches.get())
        assertEquals("the PC's window has the same stream", 1L, toPc.ended.count)
        assertTrue(windows.hasOpen(PC))
        windows.close(PC, 1u)
        until("closed on the PC") { toPc.ended.count == 0L }
        assertEquals(2, launches.get())
    }

    @Test
    fun `a second pull of the cable waits its own time`() {
        cablePulls = 2
        windows.returnWaitMs = 300
        var secondWait = 0L
        CableReturn.look = { _, _ ->
            if (launches.get() == 2 && secondWait == 0L) secondWait = System.nanoTime()
            // The next helper comes after the first return's time is over.
            if (launches.get() < 2 || System.nanoTime() - secondWait > 900_000_000L) back else starting
        }
        assertTrue(openMaps())
        until("its app opens a third time") { toPc.pictures.get() == 3 }
        assertEquals(1L, toPc.ended.count)
        assertTrue(windows.hasOpen(PC))
    }

    private fun phoneIs(locked: Boolean) =
        shadowOf(app.getSystemService(android.app.KeyguardManager::class.java)).setKeyguardLocked(locked)

    /** Whoever pulled the cable opened the same app on the phone: it stays there, and the PC's window closes. */
    @Test
    fun `an app in front on the phone isn't taken from there`() {
        CableReturn.look = { _, _ ->
            // Only the first helper came over a cable.
            CableReturn.cableHelper = { null }
            inFront = true
            back
        }
        assertTrue(openMaps())
        until("the window ends") { toPc.ended.count == 0L }
        assertEquals("asked for by hand, then by itself", listOf(false, true), unlessInFront.toList())
        assertEquals("one picture, from before", 1, toPc.pictures.get())
        until("nothing stays open") { !windows.hasOpen(PC) }
    }

    @Test
    fun `on a locked phone the app comes back to the window all the same`() {
        phoneIs(locked = true)
        try {
            CableReturn.look = { _, _ ->
                inFront = true
                back
            }
            assertTrue(openMaps())
            until("its app opens again") { toPc.pictures.get() == 2 }
            assertEquals(listOf(false, false), unlessInFront.toList())
        } finally {
            phoneIs(locked = false)
        }
    }

    /** Opens the app, does [meanwhile] while it waits for Elevated, and lets that start. */
    private fun staysClosedAfter(meanwhile: () -> Unit) {
        val looks = AtomicInteger()
        CableReturn.look = { _, _ ->
            if (looks.incrementAndGet() == 1) {
                meanwhile()
                starting
            } else {
                back
            }
        }
        assertTrue(openMaps())
        until("the window ends") { toPc.ended.count == 0L }
        assertEquals("its app doesn't open again", 1, launches.get())
        until("nothing stays open") { !windows.hasOpen(PC) }
    }

    @Test
    fun `Close all on the phone ends the wait`() = staysClosedAfter { AppWindows.CloseReceiver().onReceive(app, Intent()) }

    @Test
    fun `closing the window on the PC ends the wait`() = staysClosedAfter { windows.close(PC, 1u) }

    @Test
    fun `a yes taken back ends the wait`() = staysClosedAfter { MirrorAsk.set(app, PC, true) }

    @Test
    fun `a lost connection ends the wait`() = staysClosedAfter { AppWindows.linkLost(PC) }

    @Test
    fun `an app that was closed on the phone stays closed`() {
        CableReturn.look = { _, _ ->
            ShadowSystemClock.advanceBy(Duration.ofMillis(CableReturn.SETTLE_MS))
            Look(sameHelper = true, runs = true, mayStart = true)
        }
        assertTrue(openMaps())
        until("the window ends") { toPc.ended.count == 0L }
        assertEquals(1, launches.get())
    }

    @Test
    fun `without a cable's helper it ends as always`() {
        CableReturn.cableHelper = { null }
        CableReturn.look = { _, _ -> back }
        assertTrue(openMaps())
        until("the window ends") { toPc.ended.count == 0L }
        assertEquals(1, launches.get())
    }

    // ---- The phone's screen ----

    private fun field(name: String) = MirrorService::class.java.getDeclaredField(name).apply { isAccessible = true }

    @Test
    fun `Stop ends a mirroring that waits, and Android's capture only takes over one that is told to`() {
        val request = MirrorRequest(PC, maxSize = 1920, fps = 60, bitrate = 8_000_000, audio = false)
        val service = Robolectric.buildService(MirrorService::class.java).create().get()
        val kept = Class.forName(MirrorService::class.java.name + "\$Kept").declaredConstructors.single { !it.isSynthetic }
            .apply { isAccessible = true }.newInstance(toPc, request, ShareStops.count(PC, ScreenYes.Sight.SCREEN))
        field("pcId").set(service, PC)
        field("kept").set(service, kept)
        field("current").set(null, service)
        try {
            MirrorService.start(app, request, Activity.RESULT_OK, Intent())
            assertNull(shadowOf(app).nextStartedService)

            service.onStartCommand(Intent().setAction("app.nectarlink.android.mirror.STOP"), 0, 1)
            ShadowLooper.idleMainLooper()
            assertEquals(MirrorEndReason.STOPPED_HERE, toPc.why)
            assertNull(field("kept").get(service))
            assertFalse(MirrorService.runsFor(PC))
            assertFalse(CableReturn.allowed(app, PC, ScreenYes.Sight.SCREEN, ShareStops.count(PC, ScreenYes.Sight.SCREEN) - 1))
        } finally {
            field("current").set(null, null)
        }
    }

    /** Someone may press Play on the phone during the wait: that goes on. */
    @Test
    fun `media pauses as the sound's wait begins, and not again when it fails`() {
        val audio = app.getSystemService(AudioManager::class.java)
        audio.mode = AudioManager.MODE_NORMAL
        shadowOf(audio).setIsMusicActive(true)
        shadowOf(audio).setNextFocusRequestResponse(AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
        val looks = AtomicInteger()
        CableReturn.look = { _, _ ->
            if (looks.incrementAndGet() == 1) ShadowSystemClock.advanceBy(Duration.ofMillis(CableReturn.SETTLE_MS))
            gone
        }
        val service = Robolectric.buildService(MirrorService::class.java).create().get()
        val sound = SoundCapture(null, toPc)
        fun had(name: String, value: Any) =
            SoundCapture::class.java.getDeclaredField(name).apply { isAccessible = true }.set(sound, value)
        had("sentSound", true)
        // Recent enough to count as playing also when the wait is over.
        had("lastSoundAtMs", SystemClock.elapsedRealtime())
        field("sound").set(service, sound)
        fun method(name: String) = MirrorService::class.java.declaredMethods.single { it.name == name }.apply { isAccessible = true }
        val itself: () -> SoundCapture? = { sound }

        assertEquals(false, method("soundComesBack").invoke(service, PC, 1L, itself))
        val paused = shadowOf(audio).lastAudioFocusRequest
        assertNotNull(paused)
        method("pausePhoneMediaOnce").invoke(service, sound, false)
        assertSame(paused, shadowOf(audio).lastAudioFocusRequest)
    }

    private companion object {
        const val PC = "cable-pc"
    }
}
