// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.PipedReader
import java.io.PipedWriter
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** The helper's end of the app's control connection. */
class HelperControlTest {
    private val inputs = LinkedBlockingQueue<String>()
    private val commands = LinkedBlockingQueue<String>()
    private val replies = LinkedBlockingQueue<String>()
    private val app = PipedWriter()
    // Room for the longest lines: a full pipe makes the writer wait up to a second at a time.
    private val pipe = PipedReader(app, 2 * InputServer.MAX_LINE_CHARS)
    private val held = CountDownLatch(1)

    @After
    fun letGo() {
        held.countDown()
        runCatching { app.close() }
    }

    private fun serve(
        stuckMs: Long = 10_000,
        input: (String) -> Unit = { inputs += it },
        command: (String) -> Unit = { commands += it },
    ): CompletableFuture<Boolean> {
        val quit = CompletableFuture<Boolean>()
        val control = HelperControl(pipe, input, command, { replies += it }, stuckMs)
        thread(isDaemon = true) { quit.complete(control.run("H")) }
        return quit
    }

    private fun send(vararg lines: String) {
        lines.forEach { app.write(it + "\n") }
        app.flush()
    }

    private fun LinkedBlockingQueue<String>.next(): String? = poll(5, TimeUnit.SECONDS)

    @Test
    fun aSlowCommandHoldsUpNoInputAndNoPing() {
        serve(command = { held.await() })
        send("C pm uninstall org.example.app", "D 1.0 2.0", "PING 7", "U 1.0 2.0")
        assertEquals("D 1.0 2.0", inputs.next())
        assertEquals("U 1.0 2.0", inputs.next())
        assertEquals("SW 7 ok", replies.next())
    }

    @Test
    fun commandsRunInOrderOnTheirOwnThread() {
        serve()
        send("C svc wifi disable", "CW 3 x", "P 0", "@4 C svc wifi enable", "K 66")
        assertEquals(listOf("C svc wifi disable", "CW 3 x", "P 0"), List(3) { commands.next() })
        // For an app window's display there are none: the input side ignores it, as ever.
        assertEquals(listOf("@4 C svc wifi enable", "K 66"), List(2) { inputs.next() })
    }

    @Test
    fun aHelperWhoseInputHangsDoesntSayItsThere() {
        val busy = CountDownLatch(1)
        serve(stuckMs = 50, input = {
            busy.countDown()
            held.await()
        })
        send("K 66")
        assertTrue(busy.await(5, TimeUnit.SECONDS))
        Thread.sleep(200)
        send("PING 1", "C svc wifi enable")
        // The command after it was read, so the ping was too.
        assertEquals("C svc wifi enable", commands.next())
        assertNull(replies.poll())
    }

    @Test
    fun aLineThatIsTooLongIsLeftOutAndTheConnectionGoesOn() {
        serve()
        val writer = thread(isDaemon = true) { send("BW 12 " + "a".repeat(InputServer.MAX_LINE_CHARS), "K 66") }
        assertEquals("SW 12 fail", replies.next())
        assertEquals("K 66", inputs.next())
        writer.join(5_000)
    }

    @Test
    fun theLargestClipAPcSendsFits() {
        serve()
        // 512 KiB of text and HTML together, each in base64.
        val clip = "BW 9223372036854775807 ${"a".repeat(4 * (256 * 1024 / 3 + 1))} ${"a".repeat(4 * (256 * 1024 / 3 + 1))} 1"
        thread(isDaemon = true) { send(clip) }
        assertEquals(clip, inputs.next())
    }

    @Test
    fun quitIsToldFromAConnectionThatEnded() {
        val quit = serve()
        send(InputServer.QUIT)
        assertTrue(quit.get(5, TimeUnit.SECONDS))
    }

    @Test
    fun aConnectionThatEndsIsNotQuit() {
        val quit = serve()
        send("K 66")
        assertEquals("K 66", inputs.next())
        app.close()
        assertFalse(quit.get(5, TimeUnit.SECONDS))
    }

    @Test
    fun aSlidersOldValuesAreLeftOut() {
        val waiting = HelperCommands()
        val brightness = "C settings put system screen_brightness "
        listOf("${brightness}10", "${brightness}20", "C svc wifi enable", "${brightness}30", "${brightness}40", "P 0", "P 1")
            .forEach { assertTrue(waiting.put(it)) }
        assertEquals(listOf("${brightness}20", "C svc wifi enable", "${brightness}40", "P 1"), List(4) { waiting.take() })
        waiting.close()
        assertFalse(waiting.put("P 0"))
        assertNull(waiting.take())
    }
}
