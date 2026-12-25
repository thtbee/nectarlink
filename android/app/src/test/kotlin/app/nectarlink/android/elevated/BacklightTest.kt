// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class BacklightTest {
    @get:Rule val tmp = TemporaryFolder()

    private val boot = "6f1c1a7e-0d7b-4a51-9a3c-2b5e8f9d0c11"

    /** A fake `/sys/class` with the given nodes: path under it to (brightness, max). */
    private fun sys(vararg nodes: Pair<String, Pair<Int, Int>>): File {
        val root = File(tmp.newFolder(), "class")
        File(root, "backlight").mkdirs()
        for ((path, values) in nodes) {
            val dir = File(root, path).apply { mkdirs() }
            File(dir, "brightness").writeText("${values.first}\n")
            File(dir, "max_brightness").writeText("${values.second}\n")
        }
        return root
    }

    private fun brightness(root: File, path: String) = File(root, "$path/brightness").readText().trim().toInt()

    @Test
    fun theReportersNodeGoesToZeroAndBack() {
        // #1314: OPPO Find X9 Pro, `/sys/class/leds/lcd-backlight/brightness` at 1541.
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        val record = File(tmp.root, "record")
        val light = Backlight(root, record) { boot }
        assertTrue(light.turnOff())
        assertTrue(light.held)
        assertEquals(0, brightness(root, "leds/lcd-backlight"))
        assertTrue(record.exists())
        assertTrue(light.restore())
        assertFalse(light.held)
        assertEquals(1541, brightness(root, "leds/lcd-backlight"))
        assertFalse(record.exists())
    }

    @Test
    fun everyDisplayBacklightIsFoundInNameOrderThenTheLedOne() {
        val root = sys(
            "backlight/panel1-backlight" to (300 to 2047),
            "backlight/panel0-backlight" to (800 to 2047),
            "leds/lcd-backlight" to (500 to 255),
        )
        val dirs = Backlight(root, null) { boot }.nodes().map { File(it.dir).name }
        assertEquals(listOf("panel0-backlight", "panel1-backlight", "lcd-backlight"), dirs)
    }

    @Test
    fun allLitNodesGoDarkAndNodesAlreadyAtZeroAreLeftAlone() {
        // A foldable's outer panel that's off isn't lit up again when the screen comes back.
        val root = sys(
            "backlight/panel0-backlight" to (800 to 2047),
            "backlight/panel1-backlight" to (0 to 2047),
            "leds/lcd-backlight" to (120 to 255),
        )
        val light = Backlight(root, null) { boot }
        assertTrue(light.turnOff())
        assertEquals(0, brightness(root, "backlight/panel0-backlight"))
        assertEquals(0, brightness(root, "leds/lcd-backlight"))
        light.restore()
        assertEquals(800, brightness(root, "backlight/panel0-backlight"))
        assertEquals(0, brightness(root, "backlight/panel1-backlight"))
        assertEquals(120, brightness(root, "leds/lcd-backlight"))
    }

    @Test
    fun noBacklightMeansTheNextWayIsTried() {
        assertFalse(Backlight(sys(), null) { boot }.turnOff())
        // A node without a max, or a max of 0, isn't a backlight.
        val root = sys("leds/lcd-backlight" to (500 to 0))
        assertFalse(Backlight(root, null) { boot }.turnOff())
        assertEquals(500, brightness(root, "leds/lcd-backlight"))
    }

    @Test
    fun asLongAsTheScreenIsOffTurningItOffAgainKeepsTheFirstValue() {
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        val light = Backlight(root, null) { boot }
        light.turnOff()
        light.turnOff()
        light.restore()
        assertEquals(1541, brightness(root, "leds/lcd-backlight"))
    }

    @Test
    fun brightnessThePhoneSetWhileDarkIsWhatComesBack() {
        // Adaptive brightness wrote over the node: it goes dark again, and that level is kept.
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        val light = Backlight(root, null) { boot }
        light.turnOff()
        File(root, "leds/lcd-backlight/brightness").writeText("1470")
        light.keepDark()
        assertEquals(0, brightness(root, "leds/lcd-backlight"))
        light.restore()
        assertEquals(1470, brightness(root, "leds/lcd-backlight"))
    }

    @Test
    fun keepingDarkNeverTouchesNodesItDidntTurnOff() {
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        val light = Backlight(root, null) { boot }
        light.keepDark()
        assertEquals(1541, brightness(root, "leds/lcd-backlight"))
        assertFalse(light.restore())
    }

    @Test
    fun restoringNeverGoesAboveTheMax() {
        assertEquals(255, Backlight.restoreValue(1541, 255))
        assertEquals(1541, Backlight.restoreValue(1541, 4095))
        assertEquals(0, Backlight.restoreValue(0, 4095))
        assertEquals(0, Backlight.restoreValue(-3, 4095))
        // The max dropped while it was off: what's written still respects it.
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        val light = Backlight(root, null) { boot }
        light.turnOff()
        File(root, "leds/lcd-backlight/max_brightness").writeText("1023")
        light.restore()
        assertEquals(1023, brightness(root, "leds/lcd-backlight"))
    }

    @Test
    fun aKilledHelpersBacklightIsPutBackByTheNextOne() {
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        val record = File(tmp.root, "record")
        Backlight(root, record) { boot }.turnOff()
        assertEquals(0, brightness(root, "leds/lcd-backlight"))
        // The helper was killed; a new one starts.
        val next = Backlight(root, record) { boot }
        assertTrue(next.restoreLeftover())
        assertEquals(1541, brightness(root, "leds/lcd-backlight"))
        assertFalse(record.exists())
        assertFalse(next.restoreLeftover())
    }

    @Test
    fun aRecordFromAnEarlierBootIsIgnored() {
        val root = sys("leds/lcd-backlight" to (900 to 4095))
        val record = File(tmp.root, "record").apply {
            writeText(Backlight.recordText("an-earlier-boot", mapOf("${root.path}/leds/lcd-backlight" to 10)))
        }
        assertFalse(Backlight(root, record) { boot }.restoreLeftover())
        assertEquals(900, brightness(root, "leds/lcd-backlight"))
    }

    @Test
    fun aRecordNeverWritesAnythingButABacklightFoundNow() {
        // The record lives where the shell can write: a forged one can't aim root anywhere else.
        val root = sys("leds/lcd-backlight" to (900 to 4095))
        val elsewhere = File(tmp.root, "elsewhere").apply { mkdirs() }
        File(elsewhere, "brightness").writeText("7")
        val text = Backlight.recordText(
            boot,
            mapOf(elsewhere.path to 1, "${root.path}/backlight/../leds/lcd-backlight" to 2),
        )
        val known = setOf("${root.path}/leds/lcd-backlight")
        assertEquals(emptyMap<String, Int>(), Backlight.parseRecord(text, boot, known))
        assertEquals("7", File(elsewhere, "brightness").readText())
    }

    @Test
    fun recordsReadBackWhatWasWritten() {
        val saved = mapOf("/sys/class/backlight/panel0-backlight" to 800, "/sys/class/leds/lcd-backlight" to 1541)
        val text = Backlight.recordText(boot, saved)
        assertEquals(saved, Backlight.parseRecord(text, boot, saved.keys))
        assertEquals(emptyMap<String, Int>(), Backlight.parseRecord(text, null, saved.keys))
        assertEquals(emptyMap<String, Int>(), Backlight.parseRecord("garbage", boot, saved.keys))
    }

    @Test
    fun candidateDirsSkipNamesThatLeaveTheClass() {
        assertEquals(
            listOf("/s/backlight/a", "/s/backlight/b", "/s/leds/lcd-backlight"),
            Backlight.candidateDirs("/s", listOf("b", "..", "a", ".", "", "x/y")),
        )
        assertEquals(listOf("/s/leds/lcd-backlight"), Backlight.candidateDirs("/s", null))
    }

    @Test
    fun usableNodesHaveAMaxAndAValue() {
        assertEquals(Backlight.Node("d", 255, 0), Backlight.usable("d", 255, 0))
        assertNull(Backlight.usable("d", 0, 10))
        assertNull(Backlight.usable("d", null, 10))
        assertNull(Backlight.usable("d", 255, null))
        assertNull(Backlight.usable("d", 255, -1))
    }

    @Test
    fun aNodeThisProcessMayWriteMakesTheBacklightUsable() {
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        assertTrue(Backlight(root, null) { boot }.writable())
    }

    @Test
    fun noNodeOrOnlyNodesKeptForTheSystemLeaveTheBacklightAlone() {
        // #1314: the helper runs as the shell user, which most phones don't let write the node.
        assertFalse(Backlight(sys(), null) { boot }.writable())
        val root = sys("leds/lcd-backlight" to (1541 to 4095))
        val node = File(root, "leds/lcd-backlight/brightness")
        org.junit.Assume.assumeTrue(node.setWritable(false, false) && !node.canWrite())
        assertFalse(Backlight(root, null) { boot }.writable())
    }
}
