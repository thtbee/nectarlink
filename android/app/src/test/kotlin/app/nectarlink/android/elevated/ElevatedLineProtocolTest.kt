// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.app.Application
import android.view.KeyEvent
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import java.io.IOException
import java.io.StringReader
import java.io.Writer
import java.util.concurrent.CompletableFuture
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * Pins the line protocol between the app ([Elevated]) and the shell helper
 * ([InputServer]) from outside, without editing either (W0-AND-PIN).
 *
 * The app's end is driven through its own API with a fake helper connection:
 * the private `input` writer is swapped for [HelperEnd], which records the exact
 * bytes the app writes. Those bytes are read back with the helper's own reader
 * ([InputServer.nextLine]) and, where the helper has one, its own parser. Replies
 * the helper sends (`FI`, `FP`, `SW`) are put where the app's reader would put them.
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class ElevatedLineProtocolTest {

    /** The helper's end of the connection: every byte the app writes, and a hook per line. */
    private class HelperEnd : Writer() {
        val raw = StringBuilder()
        private val pending = StringBuilder()
        val lines = LinkedBlockingQueue<String>()
        @Volatile var onLine: (String) -> Unit = {}

        override fun write(cbuf: CharArray, off: Int, len: Int) {
            val done = mutableListOf<String>()
            synchronized(this) {
                raw.append(cbuf, off, len)
                for (i in off until off + len) {
                    val c = cbuf[i]
                    if (c == '\n') {
                        done += pending.toString()
                        pending.setLength(0)
                    } else {
                        pending.append(c)
                    }
                }
            }
            done.forEach { line ->
                lines.offer(line)
                onLine(line)
            }
        }

        override fun flush() = Unit
        override fun close() = Unit

        /** The next line the app wrote, waiting for the app's send thread. */
        fun next(): String = lines.poll(5, TimeUnit.SECONDS) ?: run {
            fail("the app wrote no line to the helper")
            ""
        }

        fun rawText(): String = synchronized(this) { raw.toString() }
    }

    private val helper = HelperEnd()

    private fun field(name: String) = Elevated::class.java.getDeclaredField(name).apply { isAccessible = true }

    @Suppress("UNCHECKED_CAST")
    private fun queue(name: String) = field(name).get(null) as LinkedBlockingQueue<String>

    @Suppress("UNCHECKED_CAST")
    private fun ackedWrites() =
        field("ackedWrites").get(null) as java.util.concurrent.ConcurrentHashMap<Long, CompletableFuture<Boolean>>

    @Before
    fun connectFakeHelper() {
        field("input").set(null, helper)
        assertTrue(Elevated.helperRunning)
    }

    @After
    fun disconnect() {
        field("input").set(null, null)
        queue("pointerStartReplies").clear()
        queue("pointerWhereReplies").clear()
    }

    /** Reads every line in [raw] the way the helper's serve loop does. */
    private fun helperReads(raw: String): List<String> = with(InputServer) {
        val reader = StringReader(raw)
        generateSequence { reader.nextLine() }.toList()
    }

    private fun b64(text: String) = java.util.Base64.getEncoder().encodeToString(text.toByteArray(Charsets.UTF_8))

    // ---- What the app writes, line by line ----

    @Test
    fun touchesScrollsAndFingersOnThePhonesOwnScreen() {
        val w = 1000f
        val h = 2000f
        assertTrue(Elevated.handleOn(null, w, h, MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.25f, 0u)))
        assertTrue(Elevated.handleOn(null, w, h, MirrorInputEvent.Touch(TouchPhase.MOVE, 0.25f, 0.5f, 0u)))
        assertTrue(Elevated.handleOn(null, w, h, MirrorInputEvent.Touch(TouchPhase.UP, 1f, 0f, 0u)))
        assertTrue(Elevated.handleOn(null, w, h, MirrorInputEvent.Touch(TouchPhase.DOWN, 0.1f, 0.2f, 2u)))
        assertTrue(Elevated.handleOn(null, w, h, MirrorInputEvent.Scroll(0.5f, 0.5f, -1.5f, 3f)))

        assertEquals("D 500.0 500.0", helper.next())
        assertEquals("M 250.0 1000.0", helper.next())
        assertEquals("U 1000.0 0.0", helper.next())
        assertEquals("MT 2 D 100.0 400.0", helper.next())
        assertEquals("S 500.0 1000.0 -1.5 3.0", helper.next())

        // The wheel as a finger, for a display of this density.
        assertTrue(Elevated.handleOn(3, w, h, MirrorInputEvent.Scroll(0.5f, 0.5f, -1.5f, 3f), finger = 2.5f))
        val wheel = helper.next()
        assertEquals("@3 SF 500.0 1000.0 -1.5 3.0 1000.0 2000.0 2.5", wheel)
        assertEquals(WheelFinger.Turn(500f, 1000f, -1.5f, 3f, w, h, 2.5f), WheelFinger.parse(wheel.removePrefix("@3 SF ")))

        // The helper's own parsers take them back.
        assertEquals(MultiTouch.Line(0, 'D', 500f, 500f), MultiTouch.parseFirst("D", "500.0 500.0"))
        assertEquals(MultiTouch.Line(2, 'D', 100f, 400f), MultiTouch.parse("2 D 100.0 400.0"))
    }

    @Test
    fun theMouseGoesWholeAndTheHelperTakesItBack() {
        val drag = MirrorInputEvent.Mouse(0.5f, 0.25f, 3u, 0f, 1.5f, false)
        assertTrue(Elevated.handleOn(3, 1000f, 2000f, drag, finger = 2.5f))
        assertTrue(Elevated.handleOn(null, 1000f, 2000f, MirrorInputEvent.Mouse(0f, 0f, 0u, 0f, 0f, true)))
        val line = helper.next()
        assertEquals("@3 MB 500.0 500.0 3 0.0 1.5 0", line)
        assertEquals(MouseEvents.Line(500f, 500f, 3, 0f, 1.5f, false), MouseEvents.parse(line.removePrefix("@3 MB ")))
        assertEquals("MB 0.0 0.0 0 0.0 0.0 1", helper.next())
    }

    @Test
    fun anAppWindowsLinesNameItsDisplayFirst() {
        assertTrue(Elevated.handleOn(3, 800f, 600f, MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u)))
        assertTrue(Elevated.handleOn(3, 800f, 600f, MirrorInputEvent.Key("back")))
        assertTrue(Elevated.handleOn(3, 800f, 600f, MirrorInputEvent.Text("a")))
        Elevated.liftFingers(3)
        Elevated.liftFingers(null)

        assertEquals("@3 D 400.0 300.0", helper.next())
        assertEquals("@3 K ${KeyEvent.KEYCODE_BACK}", helper.next())
        assertEquals("@3 T a", helper.next())
        assertEquals("@3 MX", helper.next())
        assertEquals("MX", helper.next())
    }

    @Test
    fun keysAndTheirShortcuts() {
        val keys = listOf(
            "back" to KeyEvent.KEYCODE_BACK,
            "home" to KeyEvent.KEYCODE_HOME,
            "lock" to KeyEvent.KEYCODE_SLEEP,
            "recents" to KeyEvent.KEYCODE_APP_SWITCH,
            "enter" to KeyEvent.KEYCODE_ENTER,
            "backspace" to KeyEvent.KEYCODE_DEL,
            "delete" to KeyEvent.KEYCODE_FORWARD_DEL,
            "left" to KeyEvent.KEYCODE_DPAD_LEFT,
            "right" to KeyEvent.KEYCODE_DPAD_RIGHT,
            "up" to KeyEvent.KEYCODE_DPAD_UP,
            "down" to KeyEvent.KEYCODE_DPAD_DOWN,
            "tab" to KeyEvent.KEYCODE_TAB,
            "copy" to KeyEvent.KEYCODE_COPY,
            "cut" to KeyEvent.KEYCODE_CUT,
        )
        for ((name, code) in keys) {
            assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Key(name)))
            assertEquals(name, "K $code", helper.next())
        }

        assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Key("select_all")))
        assertEquals("Y ${KeyEvent.KEYCODE_A} ${KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON}", helper.next())

        assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Key("notifications")))
        val shade = helper.next()
        assertEquals("C cmd statusbar expand-notifications", shade)
        assertTrue(HelperAllowedCommands.isAllowedCommand(shade.removePrefix("C ")))

        // Not on an app window's display, and an unknown key: nothing is sent, and true.
        assertTrue(Elevated.handleOn(4, 1f, 1f, MirrorInputEvent.Key("notifications")))
        assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Key("no-such-key")))
        Elevated.pointerStop()
        assertEquals("FX", helper.next())

        assertTrue(Elevated.keyCode(KeyEvent.KEYCODE_A, 0))
        assertTrue(Elevated.keyCode(KeyEvent.KEYCODE_A, KeyEvent.META_SHIFT_ON))
        assertEquals("K ${KeyEvent.KEYCODE_A}", helper.next())
        assertEquals("Y ${KeyEvent.KEYCODE_A} ${KeyEvent.META_SHIFT_ON}", helper.next())
    }

    @Test
    fun typedTextIsAKeyAnEnterOrAPasteThroughTheClipboard() {
        assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Text("")))
        for (enter in listOf("\n", "\r", "\r\n")) {
            assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Text(enter)))
        }
        assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Text("x")))
        assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Text("héllo")))

        repeat(3) { assertEquals("K ${KeyEvent.KEYCODE_ENTER}", helper.next()) }
        assertEquals("T x", helper.next())
        assertEquals("B ${b64("héllo")}  0", helper.next())
        assertEquals("K ${KeyEvent.KEYCODE_PASTE}", helper.next())
    }

    @Test
    fun typingOnALockedPhonesAppWindowSendsKeysNotTheClipboard() {
        // #1586: `@<display> T <text>`, the whole text on one line.
        assertTrue(Elevated.typeTextOn(7, "hello world"))
        assertEquals("@7 T hello world", helper.next())

        // Nothing to type: nothing sent.
        assertTrue(Elevated.typeTextOn(7, ""))
        Elevated.pointerStop()
        assertEquals("FX", helper.next())
    }

    @Test
    fun volumeMouseAndGamepad() {
        assertTrue(Elevated.setMusicVolume(5))
        assertTrue(Elevated.pointerMove(3, -2, 1, -1))
        Elevated.pointerStop()
        assertTrue(Elevated.sendGamepad(1, -2, 3, -4, 5, 6, 7))
        assertTrue(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Gamepad(9u, 1, -1, 2, -2, 3u, 4u)))

        assertEquals("V 5", helper.next())
        assertEquals("FM 3 -2 1 -1", helper.next())
        assertEquals("FX", helper.next())
        assertEquals("G 1 -2 3 -4 5 6 7", helper.next())
        assertEquals("G 9 1 -1 2 -2 3 4", helper.next())
    }

    // ---- Questions the app waits on, and the helper's replies ----

    @Test
    fun pointerStartAsksWithFsAndReadsFi() {
        val starts = queue("pointerStartReplies")
        helper.onLine = { if (it.startsWith("FS ")) starts.offer("FI 1080 2400 1.5") }

        assertEquals(Elevated.PointerInfo(1080, 2400, 1.5f), Elevated.pointerStart("left", 0.5f))
        assertEquals("FS left 0.5", helper.next())
    }

    @Test
    fun aStaleFpCannotAnswerAPointerStart() {
        // FI and FP have queues of their own since the pointer-where change (#1455).
        queue("pointerWhereReplies").offer("FP 1.0 1.0")
        val starts = queue("pointerStartReplies")
        helper.onLine = { if (it.startsWith("FS ")) starts.offer("FI 720 1600 2.0") }

        assertEquals(Elevated.PointerInfo(720, 1600, 2f), Elevated.pointerStart("right", 0.25f))
        assertEquals("FS right 0.25", helper.next())
        // The phone sits above the PC (#1450).
        assertEquals(Elevated.PointerInfo(720, 1600, 2f), Elevated.pointerStart("bottom", 0.75f))
        assertEquals("FS bottom 0.75", helper.next())
    }

    @Test
    fun aPointerStartWithABadAnswerIsNull() {
        val starts = queue("pointerStartReplies")
        for (bad in listOf("FI 1080 2400", "FI 0 2400 1.5", "FI 1080 2400 0", "FI a b c", "FI 1080 -1 1.5")) {
            helper.onLine = { if (it.startsWith("FS ")) starts.offer(bad) }
            assertNull(bad, Elevated.pointerStart("left", 0.5f))
            assertEquals("FS left 0.5", helper.next())
        }
    }

    @Test
    fun pointerWhereAsksWithFwAndReadsFp() {
        val wheres = queue("pointerWhereReplies")
        // An answer left over from an earlier question is dropped first.
        wheres.offer("FP 9.0 9.0")
        helper.onLine = { if (it == "FW") wheres.offer("FP 12.5 30.0") }

        assertEquals(12.5f to 30f, Elevated.pointerWhere())
        assertEquals("FW", helper.next())
    }

    @Test
    fun pointerWhereIsNullWhenTheHelperCantSay() {
        val wheres = queue("pointerWhereReplies")
        // What the helper answers when `dumpsys input` doesn't say (#1455).
        assertEquals("FP -1 -1", PointerWhereRunner.UNKNOWN)
        for (answer in listOf(PointerWhereRunner.UNKNOWN, "FP 3.0", "FP x y", "FP -1 5")) {
            helper.onLine = { if (it == "FW") wheres.offer(answer) }
            assertNull(answer, Elevated.pointerWhere())
            assertEquals("FW", helper.next())
        }
    }

    @Test
    fun theClipboardWriteIsAckedBySeq() {
        val acked = ackedWrites()
        var seen: Pair<Long, String>? = null
        helper.onLine = { line ->
            if (line.startsWith("BW ")) {
                // The helper parses it, writes the clip and answers `SW <seq> ok`.
                val parsed = HelperClipboard.parseClipboardWrite(line.removePrefix("BW "))
                seen = parsed
                parsed?.let { (seq, _) -> acked[seq]?.complete(true) }
            }
        }
        var took = false
        // Not on the main thread, which doesn't wait for the helper.
        val worker = Thread { took = Elevated.setClipboard("hi there", "<b>hi</b>", sensitive = true) }
        worker.start()
        worker.join(10_000)

        assertTrue(took)
        val line = helper.next()
        val (seq, clip) = checkNotNull(seen) { "the helper got no BW line" }
        assertEquals("BW $seq ${b64("hi there")} ${b64("<b>hi</b>")} 1", line)
        assertEquals("${b64("hi there")} ${b64("<b>hi</b>")} 1", clip)
        assertTrue(acked.isEmpty())
    }

    @Test
    fun aClipThatDoesntFitGoesWithoutItsHtmlOrNotAtAll() {
        // The most a PC sends, text and HTML together (CLIP_MAX_BYTES).
        val half = "a".repeat(256 * 1024)
        assertEquals("${b64(half)} ${b64(half)} 0", Elevated.clipLine(half, half, false))
        val whole = "a".repeat(500 * 1024)
        assertEquals("${b64(whole)}  1", Elevated.clipLine(whole, whole, true))
        assertNull(Elevated.clipLine("a".repeat(600 * 1024), null, false))
        // The app writes such a clip itself, and typed text isn't replaced by a paste of what was copied before.
        assertFalse(Elevated.setClipboard("a".repeat(600 * 1024), null, display = 2))
        assertFalse(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Text("a".repeat(600 * 1024))))
        Elevated.pointerStop()
        assertEquals("FX", helper.next())
    }

    @Test
    fun controllingThisPhoneShowsThePointerAgainOnceAnotherTookIt() {
        val starts = queue("pointerStartReplies")
        helper.onLine = { if (it.startsWith("FS ")) starts.offer("FI 1920 1080 1.0") }
        val context = org.robolectric.RuntimeEnvironment.getApplication()
        val move = app.nectarlink.core.DeviceInput.Move(4f, 0f)
        assertTrue(DeviceControl.handle(context, move))
        assertTrue(DeviceControl.handle(context, move))
        assertEquals(listOf("FS left 0.5", "FM 6 0 0 0", "FM 6 0 0 0"), List(3) { helper.next() })

        // A PC's mouse left, and the pointer went with it.
        Elevated.pointerStop()
        assertTrue(DeviceControl.handle(context, move))
        assertEquals(listOf("FX", "FS left 0.5", "FM 6 0 0 0"), List(3) { helper.next() })
        DeviceControl.stop()
        assertEquals("FX", helper.next())
    }

    @Test
    fun anAppWindowsClipboardIsNotAcked() {
        assertTrue(Elevated.setClipboard("x", null, display = 2))
        assertEquals("@2 B ${b64("x")}  0", helper.next())
    }

    @Test
    fun theMainThreadNeverWaitsForAClipboardAck() {
        assertFalse(Elevated.setClipboard("x", null))
        Elevated.pointerStop()
        assertEquals("FX", helper.next())
    }

    // ---- Lines that must never reach the helper ----

    @Test
    fun aLineBreakNeverReachesTheHelper() {
        // Refused before writing, so a typed line break can't start a second command.
        assertNull(Elevated.pointerStart("left\nQUIT", 0.5f))
        assertNull(Elevated.pointerStart("left\rQUIT", 0.5f))
        assertTrue(Elevated.typeTextOn(1, "a\nQUIT"))
        assertTrue(Elevated.typeTextOn(1, "a\rQUIT"))
        Elevated.pointerStop()

        assertEquals("FX", helper.next())
        assertEquals("FX\n", helper.rawText())
        // Still connected after a refused line (#528).
        assertTrue(Elevated.helperRunning)
    }

    @Test
    fun withoutAHelperNothingIsSent() {
        field("input").set(null, null)
        assertFalse(Elevated.helperRunning)
        assertFalse(Elevated.typeTextOn(1, "a"))
        assertFalse(Elevated.handleOn(null, 1f, 1f, MirrorInputEvent.Text("a")))
        assertFalse(Elevated.setMusicVolume(1))
        assertFalse(Elevated.pointerMove(1, 1, 0, 0))
        assertNull(Elevated.pointerStart("left", 0.5f))
        assertNull(Elevated.pointerWhere())
        assertFalse(Elevated.setClipboard("x", null, display = 1))
        assertEquals("", helper.rawText())
    }

    // ---- The helper's reader, on the exact bytes the app wrote ----

    @Test
    fun theHelperReadsBackExactlyTheLinesTheAppWrote() {
        assertTrue(Elevated.typeTextOn(2, "one"))
        assertTrue(Elevated.setMusicVolume(4))
        assertTrue(Elevated.handleOn(null, 10f, 10f, MirrorInputEvent.Touch(TouchPhase.UP, 0.5f, 0.5f, 0u)))
        Elevated.liftFingers(2)
        val written = List(4) { helper.next() }

        assertEquals(listOf("@2 T one", "V 4", "U 5.0 5.0", "@2 MX"), written)
        assertEquals(written, helperReads(helper.rawText()))
    }

    @Test
    fun theHelpersReaderTakesLinesItsOwnWay() {
        // A bare `\r` is no line break, so a `\r` in typed text can't start a command.
        assertEquals(listOf("T aQUIT"), helperReads("T a\rQUIT\n"))
        assertEquals(listOf("K 66", "V 3"), helperReads("K 66\r\nV 3\n"))
        // The last line without `\n` still counts; nothing at all is the end.
        assertEquals(listOf("V 1", "FX"), helperReads("V 1\nFX"))
        assertEquals(emptyList<String>(), helperReads(""))
        // Empty lines are lines.
        assertEquals(listOf("", "H"), helperReads("\nH\n"))
    }

    @Test
    fun aLineOverTheCapIsNotRead() {
        with(InputServer) {
            assertEquals("1234", StringReader("1234\n").nextLine(maxChars = 4))
            try {
                StringReader("12345\n").nextLine(maxChars = 4)
                fail("a line over the cap was read")
            } catch (expected: IOException) {
                assertEquals("line too long", expected.message)
            }
            // The line cap, as the helper uses it.
            assertEquals(720 * 1024, MAX_LINE_CHARS)
            val longest = "T " + "a".repeat(MAX_LINE_CHARS - 2)
            assertEquals(longest, StringReader(longest + "\n").nextLine())
            try {
                StringReader(longest + "a\n").nextLine()
                fail("a line over MAX_LINE_CHARS was read")
            } catch (expected: IOException) {
                assertEquals("line too long", expected.message)
            }
        }
    }

    @Test
    fun theHelpersControlWords() {
        assertEquals("QUIT", InputServer.QUIT)
        assertEquals("stay", InputServer.STAY)
        assertEquals("WD", InputServer.WATCHDOG)
        assertEquals("PICKUP", InputServer.PICKUP)
        assertEquals("LIT", InputServer.LIT)
        assertEquals("IL\t", InputServer.DIAG)
        assertEquals("CLIPIMG", HelperClipboard.CLIP_IMAGE_CMD)
        assertEquals("CLIPIMG\t", HelperClipboard.CLIP_IMAGE_PREFIX)
        assertEquals("CLIPIMG_LARGE\t", HelperClipboard.CLIP_IMAGE_LARGE_PREFIX)
        assertEquals("OK", InputServer.MANAGE_DONE)
        assertEquals("NO", InputServer.MANAGE_REFUSED)
        assertEquals("FAIL", InputServer.MANAGE_FAILED)
        assertEquals(100_000, HelperApps.MAX_APP_USER)
    }

    @Test
    fun repliesTheHelperFormatsTheAppParses() {
        // `CR`: a clipboard read (#1315).
        val clip = HelperClipboard.formatClipboardReadReply(5, "text", "<i>t</i>", sensitive = false, own = true, timestampMs = 42)
        assertEquals("CR\t5\tclip\t${b64("text")}\t${b64("<i>t</i>")}\t0\t1\t42", clip)
        assertEquals(5L to Elevated.ClipboardRead.Clip("text", "<i>t</i>", false, true, 42), Elevated.parseClipboardReadReply(clip))
        assertEquals("CR\t6\tempty", HelperClipboard.formatClipboardReadReply(6, null, null, false, false, 0))
        assertEquals(6L to Elevated.ClipboardRead.Empty, Elevated.parseClipboardReadReply("CR\t6\tempty"))

        // `MANAGE`: one word back.
        assertEquals(Elevated.ManageReply.DONE, Elevated.parseManageReply(InputServer.MANAGE_DONE))
        assertEquals(Elevated.ManageReply.REFUSED, Elevated.parseManageReply(InputServer.MANAGE_REFUSED))
        assertEquals(Elevated.ManageReply.FAILED, Elevated.parseManageReply(InputServer.MANAGE_FAILED))
        assertEquals(Elevated.ManageReply.DONE, Elevated.parseManageReply(" OK \n"))
        for (bad in listOf(null, "", "ok", "YES", "OK OK")) {
            assertEquals(bad.toString(), Elevated.ManageReply.FAILED, Elevated.parseManageReply(bad))
        }

        // Malformed replies are dropped, never half-read.
        for (bad in listOf("CR", "CR\t5", "CR\tx\tempty", "CR\t5\tclip\t!!\t\t0\t0\t1", "CR\t5\tclip\taGk=", "CR\t5\tother", "XR\t5\tempty")) {
            assertNull(bad, Elevated.parseClipboardReadReply(bad))
        }
    }
}
