// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.proximity

import app.nectarlink.core.ProximityRadio
import app.nectarlink.core.ProximityScanTarget
import java.util.UUID
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Stands in for Android's scanner: the emulator has no Bluetooth LE. */
private class FakeScanner(var refuses: Boolean = false) : BleScanner {
    val started = mutableListOf<ScanSpec>()
    var stops = 0
    var current: ScanSpec? = null

    override fun start(spec: ScanSpec, listener: BleScanner.Listener): Boolean {
        started += spec
        current = if (refuses) null else spec
        return !refuses
    }

    override fun stop() {
        stops++
        current = null
    }
}

private val ignore = object : BleScanner.Listener {
    override fun heard(data: ByteArray, rssi: Int) {}
    override fun failed() {}
}

class ProximityScanPlannerTest {
    private val window = ProximityScanPlanner.WINDOW_MS

    /** A PC's three frames around window [w] (w-1, w, w+1), told apart by their tag. */
    private fun frames(w: Int) = (w - 1..w + 1).map { n -> byteArrayOf(0x4E, 0x43, 0x54, 0x52, 2) + ByteArray(8) { n.toByte() } }

    private fun target(pc: String, w: Int, uuids: List<String> = emptyList()) = ProximityScanTarget(pc, frames(w), uuids)

    private fun spec(vararg targets: ProximityScanTarget) =
        ProximityScanPlanner.scanSpec(targets.toList(), ProximityRadio.ON)

    @Test
    fun `nothing to listen for scans nothing`() {
        val scanner = FakeScanner()
        val planner = ProximityScanPlanner(scanner, ignore)
        assertNull(ProximityScanPlanner.scanSpec(emptyList(), ProximityRadio.ON))
        // A PC that never gave its beacon secret has no frames either.
        assertNull(ProximityScanPlanner.scanSpec(listOf(ProximityScanTarget("pc", emptyList(), emptyList())), ProximityRadio.ON))
        assertNull(planner.apply(null, 1_000))
        assertTrue(scanner.started.isEmpty())
        assertEquals(0, scanner.stops)
    }

    @Test
    fun `the scan stops when there's nothing left to listen for`() {
        val scanner = FakeScanner()
        val planner = ProximityScanPlanner(scanner, ignore)
        planner.apply(spec(target("pc", 10)), 10 * window + 5_000)
        assertNull(planner.apply(null, 10 * window + 6_000))
        assertEquals(1, scanner.stops)
        assertNull(planner.running)
    }

    @Test
    fun `filters are rebuilt for each beacon window, and only then`() {
        val scanner = FakeScanner()
        val planner = ProximityScanPlanner(scanner, ignore)
        val start = 10 * window + 60_000
        val due = planner.apply(spec(target("pc", 10)), start)
        assertEquals(1, scanner.started.size)
        assertEquals(3, scanner.current!!.frames.size)
        // Checked again at the next window.
        assertEquals(11 * window + ProximityScanPlanner.WINDOW_SLACK_MS, due)

        // The same PC with the same frames, later in the window: no restart.
        planner.apply(spec(target("pc", 10)), start + 120_000)
        planner.apply(spec(target("pc", 10)), start + 600_000)
        assertEquals(1, scanner.started.size)

        // The window rolls over: the core gives the next frames, and the filters follow.
        val next = planner.apply(spec(target("pc", 11)), 11 * window + ProximityScanPlanner.WINDOW_SLACK_MS)
        assertEquals(2, scanner.started.size)
        assertEquals(spec(target("pc", 11)), scanner.current)
        assertEquals(12 * window + ProximityScanPlanner.WINDOW_SLACK_MS, next)
    }

    @Test
    fun `frames and UUIDs from every PC go in one scan, in any order`() {
        val mac = "0F1E2D3C-4B5A-4987-A654-3210FEDCBA98"
        val one = spec(target("a", 10), target("mac", 10, listOf(mac)))!!
        val other = spec(target("mac", 10, listOf(mac)), target("a", 10))!!
        assertEquals(one, other)
        assertEquals(setOf(mac.lowercase()), one.uuids)
        // Malformed frames are left out.
        val odd = ProximityScanPlanner.scanSpec(listOf(ProximityScanTarget("x", listOf(ByteArray(5)), emptyList())), ProximityRadio.ON)
        assertNull(odd)
        assertArrayEquals(frames(10)[0], one.frameBytes().first { it.contentEquals(frames(10)[0]) })
    }

    @Test
    fun `no more than four starts in 30 seconds`() {
        val scanner = FakeScanner()
        val planner = ProximityScanPlanner(scanner, ignore)
        val t0 = 10 * window + 1_000
        var due: Long? = null
        // Six different things to listen for in six seconds (PCs coming and going).
        for (i in 0 until 6) due = planner.apply(spec(target("pc", 20 + i)), t0 + i * 1_000L)
        assertEquals(ProximityScanPlanner.MAX_STARTS, scanner.started.size)
        // Held back: try again once the first start is 30 s old.
        assertEquals(t0 + ProximityScanPlanner.START_PERIOD_MS, due)
        assertEquals(spec(target("pc", 23)), planner.running)

        val later = planner.apply(spec(target("pc", 25)), t0 + ProximityScanPlanner.START_PERIOD_MS)
        assertEquals(5, scanner.started.size)
        assertEquals(spec(target("pc", 25)), planner.running)
        assertEquals(11 * window + ProximityScanPlanner.WINDOW_SLACK_MS, later)
    }

    @Test
    fun `a scan Android refused or stopped is tried again`() {
        val scanner = FakeScanner(refuses = true)
        val planner = ProximityScanPlanner(scanner, ignore)
        val now = 10 * window + 1_000
        assertEquals(now + ProximityScanPlanner.RETRY_MS, planner.apply(spec(target("pc", 10)), now))
        assertNull(planner.running)

        scanner.refuses = false
        planner.apply(spec(target("pc", 10)), now + ProximityScanPlanner.RETRY_MS)
        assertEquals(spec(target("pc", 10)), planner.running)
        planner.failed()
        // Not at once: a phone that always refuses would be asked without end.
        val started = now + ProximityScanPlanner.RETRY_MS
        assertEquals(started + ProximityScanPlanner.RETRY_MS, planner.apply(spec(target("pc", 10)), started + 5_000))
        assertEquals(2, scanner.started.size)
        planner.apply(spec(target("pc", 10)), started + ProximityScanPlanner.RETRY_MS)
        assertEquals(3, scanner.started.size)
    }

    @Test
    fun `a scan that keeps stopping waits longer each time until something is heard`() {
        val waits = (1..8).map { ProximityScanPlanner.backoffMs(it) / 1_000 }
        assertEquals(listOf<Long>(30, 60, 120, 240, 480, 900, 900, 900), waits)

        val scanner = FakeScanner()
        val planner = ProximityScanPlanner(scanner, ignore)
        val now = 10 * window + 1_000
        planner.apply(spec(target("pc", 10)), now)
        planner.failed()
        planner.failed()
        planner.apply(spec(target("pc", 10)), now + 45_000)
        assertEquals(1, scanner.started.size)
        planner.works()
        planner.apply(spec(target("pc", 10)), now + 46_000)
        assertEquals(2, scanner.started.size)
    }

    @Test
    fun `measuring listens hard, then gently again`() {
        val scanner = FakeScanner()
        val planner = ProximityScanPlanner(scanner, ignore)
        val now = 10 * window + 1_000
        planner.apply(ProximityScanPlanner.scanSpec(listOf(target("pc", 10)), ProximityRadio.ON, fast = true), now)
        assertTrue(scanner.current!!.fast)
        planner.apply(spec(target("pc", 10)), now + 10_000)
        assertEquals(false, scanner.current!!.fast)
    }

    @Test
    fun `the core hears whether this phone can listen`() {
        assertEquals(ProximityRadio.ON, ProximityScanPlanner.radio(sdk = 34, bluetoothOn = true, scanAllowed = true))
        assertEquals(ProximityRadio.OFF, ProximityScanPlanner.radio(sdk = 34, bluetoothOn = false, scanAllowed = true))
        assertEquals(ProximityRadio.NO_PERMISSION, ProximityScanPlanner.radio(sdk = 34, bluetoothOn = true, scanAllowed = false))
        // Android 8 to 11 need location to scan, which NectarLink never asks for.
        assertEquals(ProximityRadio.NO_PERMISSION, ProximityScanPlanner.radio(sdk = 30, bluetoothOn = true, scanAllowed = true))
        // And it doesn't listen then, whatever there is to listen for.
        for (radio in listOf(ProximityRadio.OFF, ProximityRadio.NO_PERMISSION)) {
            assertNull(ProximityScanPlanner.scanSpec(listOf(target("pc", 10)), radio))
        }
    }

    @Test
    fun `a UUID reaches the core as its 16 bytes, most significant first`() {
        val uuid = UUID.fromString("00112233-4455-6677-8899-aabbccddeeff")
        assertArrayEquals(ByteArray(16) { (it * 0x11).toByte() }, ProximityScanPlanner.uuidBytes(uuid))
    }

    @Test
    fun `windows start every 15 minutes of the clock`() {
        assertEquals(window + ProximityScanPlanner.WINDOW_SLACK_MS, ProximityScanPlanner.nextWindowAtMs(0))
        assertEquals(window + ProximityScanPlanner.WINDOW_SLACK_MS, ProximityScanPlanner.nextWindowAtMs(window - 1))
        assertEquals(2 * window + ProximityScanPlanner.WINDOW_SLACK_MS, ProximityScanPlanner.nextWindowAtMs(window))
    }
}
