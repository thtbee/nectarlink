// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

class PointerFlowSupportTest {
    private val mouse = "NectarLink Virtual Mouse"

    @Test
    fun `parses standard single-line pointer entry`() {
        val dump = """
            Input Reader State:
              Device 12: NectarLink Virtual Mouse
                Generation: 45
                IsExternal: true
            Input Dispatcher State:
              DeviceId(12): isHovering=true Pointer(id=0, MOUSE) at (540.0, 1200.5)
        """.trimIndent()
        val at = PointerPositionParser.parse(dump, mouse)
        assertEquals(540.0f to 1200.5f, at)
    }

    @Test
    fun `a virtual mouse just taken away is told from the next one`() {
        val dump = """
            Input Reader State:
              Device 3: gpio-keys
              Device 11: NectarLink Virtual Mouse
              Device 12: NectarLink Virtual Mouse
              Device 13: NectarLink Virtual Mouse 2
        """.trimIndent()
        assertEquals(listOf("11", "12"), PointerPositionParser.deviceIds(dump, mouse))
        assertEquals(emptyList<String>(), PointerPositionParser.deviceIds("  12: NectarLink Virtual Mouse", mouse))
    }

    @Test
    fun `parses multi-line pointer entry and flexible spacing`() {
        val dump = """
            Input Reader State:
              Device  7 :  NectarLink Virtual Mouse
            Input Dispatcher State:
              DeviceId( 7 ) :
                isHovering=true
                Pointer( id = 0 ,  MOUSE ) at ( 123.5 , 456 )
        """.trimIndent()
        assertEquals(123.5f to 456f, PointerPositionParser.parse(dump, mouse))
    }

    @Test
    fun `parses Pointer variants with toolType, TOOL_TYPE_MOUSE, or reordered arguments`() {
        val variants = listOf(
            "Pointer(id=0, toolType=MOUSE) at (10.0, 20.0)",
            "Pointer(id=0, toolType = TOOL_TYPE_MOUSE) at (10.0, 20.0)",
            "Pointer(id=0, TOOL_TYPE_MOUSE) at (10.0, 20.0)",
            "Pointer(0, mouse) at (10.0, 20.0)",
            "Pointer(id=0, MOUSE, displayId=0) at (10.0, 20.0)",
            "Pointer(MOUSE, id=0) (10.0, 20.0)",
        )
        for (variant in variants) {
            val dump = """
                Device 4: NectarLink Virtual Mouse
                  DeviceId(4): $variant
            """.trimIndent()
            assertEquals(variant, 10.0f to 20.0f, PointerPositionParser.parse(dump, mouse))
        }
    }

    @Test
    fun `falls back to Position line inside the matching DeviceId block`() {
        val dump = """
            Input Reader State:
              Device 12: NectarLink Virtual Mouse
            PointerChoreographer:
              MousePointerControllers:
                DeviceId(12):
                  PointerController:
                    DisplayId: 0
                    Position: (320.25, 640.5)
                DeviceId(13):
                  PointerController:
                    Position: (999.0, 888.0)
        """.trimIndent()
        assertEquals(320.25f to 640.5f, PointerPositionParser.parse(dump, mouse))
    }

    @Test
    fun `prefers explicit mouse Pointer entry over fallback Position line`() {
        val dump = """
            Device 12: NectarLink Virtual Mouse
            PointerChoreographer:
              DeviceId(12):
                Position: (100.0, 200.0)
            Input Dispatcher State:
              DeviceId(12): Pointer(id=0, MOUSE) at (300.0, 400.0)
        """.trimIndent()
        assertEquals(300.0f to 400.0f, PointerPositionParser.parse(dump, mouse))
    }

    @Test
    fun `ignores non-mouse pointers and non-zero pointer ids`() {
        val dump = """
            Device 12: NectarLink Virtual Mouse
              DeviceId(12):
                Pointer(id=0, FINGER) at (11.0, 22.0)
                Pointer(id=0, STYLUS) at (33.0, 44.0)
                Pointer(id=1, MOUSE, displayId=0) at (55.0, 66.0)
                Pointer(id=10, MOUSE) at (77.0, 88.0)
        """.trimIndent()
        assertNull(PointerPositionParser.parse(dump, mouse))
    }

    @Test
    fun `never matches another device's pointer or prefix device id`() {
        val dump = """
            Input Reader State:
              Device 12: NectarLink Virtual Mouse
              Device 13: Bluetooth Mouse
              Device 120: Other Virtual Mouse
            Input Dispatcher State:
              DeviceId(13): Pointer(id=0, MOUSE) at (10.0, 20.0)
              DeviceId(120): Pointer(id=0, MOUSE) at (30.0, 40.0)
              DeviceId(12):
                isHovering=false
              DeviceId(13):
                Pointer(id=0, MOUSE) at (50.0, 60.0)
              DeviceId(12):
                isHovering=false

                Pointer(id=0, MOUSE) at (70.0, 80.0)
              DeviceId(12): none  DeviceId(13): Pointer(id=0, MOUSE) at (90.0, 100.0)
        """.trimIndent()
        assertNull(PointerPositionParser.parse(dump, mouse))
    }

    @Test
    fun `returns null for missing device, suffix-only name match, or dump without position`() {
        val suffixOnly = """
            Device 12: NectarLink Virtual Mouse 2
              DeviceId(12): Pointer(id=0, MOUSE) at (10.0, 20.0)
        """.trimIndent()
        assertNull(PointerPositionParser.parse(suffixOnly, mouse))

        val android13 = """
            Input Reader State:
              Device 5: NectarLink Virtual Mouse
                Generation: 12
                Classes: CURSOR
            Input Dispatcher State:
              DispatchEnabled: true
        """.trimIndent()
        assertNull(PointerPositionParser.parse(android13, mouse))
        assertNull(PointerPositionParser.parse(android13, ""))
    }

    @Test
    fun `coalesces consecutive pure relative moves while keeping exact order around buttons and scroll`() {
        val queue = InputCommandQueue()
        queue.put("FM 10 -4 0 0")
        queue.put("FM 5 9 0 0")
        queue.put("FM -3 1 0 0")
        // Button press stays separate from the drag that follows.
        queue.put("FM 0 0 1 0")
        queue.put("FM 4 0 1 0")
        queue.put("FM 6 -2 1 0")
        // Button release stays separate from post-release motion.
        queue.put("FM 0 0 0 0")
        queue.put("FM 2 3 0 0")
        queue.put("FM 8 7 0 0")
        // Scroll breaks coalescing before and after.
        queue.put("FM 0 0 0 1")
        queue.put("FM 1 1 0 0")
        queue.put("FM 2 2 0 0")
        // Non-move command breaks coalescing too.
        queue.put("K 62")
        queue.put("FM 5 0 0 0")
        queue.put("FM -5 0 0 0")

        val drained = mutableListOf<String>()
        while (true) {
            drained += queue.pollNow() ?: break
        }
        assertEquals(
            listOf(
                "FM 12 6 0 0",
                "FM 0 0 1 0",
                "FM 10 -2 1 0",
                "FM 0 0 0 0",
                "FM 10 10 0 0",
                "FM 0 0 0 1",
                "FM 3 3 0 0",
                "K 62",
                "FM 0 0 0 0",
            ),
            drained,
        )
    }

    @Test
    fun `saturates summed moves, resets button state on FS and FX, and passes malformed lines through`() {
        val queue = InputCommandQueue()
        queue.put("FM ${Int.MAX_VALUE} ${Int.MIN_VALUE} 0 0")
        queue.put("FM 10 -10 0 0")
        queue.put("FM 0 0 1 0")
        queue.put("FX")
        queue.put("FS left 0.5")
        queue.put("FM 1 2 0 0")
        queue.put("FM 3 4 0 0")
        queue.put("FM bad line")

        assertEquals("FM ${Int.MAX_VALUE} ${Int.MIN_VALUE} 0 0", queue.pollNow())
        assertEquals("FM 0 0 1 0", queue.pollNow())
        assertEquals("FX", queue.pollNow())
        assertEquals("FS left 0.5", queue.pollNow())
        assertEquals("FM 4 6 0 0", queue.pollNow())
        assertEquals("FM bad line", queue.pollNow())
        assertNull(queue.pollNow())
    }

    @Test
    fun `coalesces tail move even at capacity and unblocks waiters on close`() {
        val queue = InputCommandQueue(maxEntries = 1)
        assertTrue(queue.put("FM 5 0 0 0"))
        // Must coalesce without blocking despite maxEntries = 1.
        assertTrue(queue.put("FM 7 0 0 0"))
        assertEquals("FM 12 0 0 0", queue.pollNow())

        val taken = AtomicReference<String?>("sentinel")
        val done = CountDownLatch(1)
        thread(isDaemon = true) {
            taken.set(queue.take())
            done.countDown()
        }
        Thread.sleep(20)
        queue.close()
        assertTrue(done.await(2, TimeUnit.SECONDS))
        assertNull(taken.get())
        assertFalse(queue.put("FM 1 0 0 0"))
    }

    @Test
    fun `where runner executes off caller thread and drops superseded requests`() {
        val executor = Executors.newSingleThreadExecutor()
        try {
            val firstStarted = CountDownLatch(1)
            val releaseFirst = CountDownLatch(1)
            val thirdDone = CountDownLatch(1)
            val calls = AtomicInteger(0)
            val callerThread = Thread.currentThread()
            val queryThread = AtomicReference<Thread?>()
            val replies = CopyOnWriteArrayList<String>()

            val runner = PointerWhereRunner(
                query = {
                    val n = calls.incrementAndGet()
                    queryThread.set(Thread.currentThread())
                    if (n == 1) {
                        firstStarted.countDown()
                        releaseFirst.await(2, TimeUnit.SECONDS)
                        "FP 1 1"
                    } else {
                        "FP 3 3"
                    }
                },
                executor = executor,
            )

            // Request 1 starts and blocks; caller returns immediately.
            runner.request { replies += "r1:$it" }
            assertTrue(firstStarted.await(2, TimeUnit.SECONDS))
            assertTrue(queryThread.get() !== callerThread)

            // Requests 2 and 3 arrive while 1 is running; 1 and 2 are superseded.
            runner.request { replies += "r2:$it" }
            runner.request {
                replies += "r3:$it"
                thirdDone.countDown()
            }

            releaseFirst.countDown()
            assertTrue(thirdDone.await(2, TimeUnit.SECONDS))
            assertEquals(2, calls.get())
            assertEquals(listOf("r3:FP 3 3"), replies.toList())
        } finally {
            executor.shutdownNow()
        }
    }

    @Test
    fun `where runner cancel drops in-flight reply`() {
        val executor = Executors.newSingleThreadExecutor()
        try {
            val started = CountDownLatch(1)
            val release = CountDownLatch(1)
            val finished = CountDownLatch(1)
            val replies = CopyOnWriteArrayList<String>()

            val runner = PointerWhereRunner(
                query = {
                    started.countDown()
                    release.await(2, TimeUnit.SECONDS)
                    finished.countDown()
                    "FP 50 60"
                },
                executor = executor,
            )

            runner.request { replies += it }
            assertTrue(started.await(2, TimeUnit.SECONDS))
            runner.cancel()
            release.countDown()
            assertTrue(finished.await(2, TimeUnit.SECONDS))
            // Drain the single-thread executor before asserting no reply ran.
            executor.submit(Runnable {}).get(2, TimeUnit.SECONDS)
            assertTrue(replies.isEmpty())
        } finally {
            executor.shutdownNow()
        }
    }
}
