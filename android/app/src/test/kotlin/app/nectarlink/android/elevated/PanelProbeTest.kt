// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File

class PanelProbeTest {
    private val boot = "6f1c1a7e-0d7b-4a51-9a3c-2b5e8f9d0c11"

    @Test
    fun aChildKilledLookingUpThePanelsKeepsTheHelperFromIt() {
        // #1314: ColorOS 16 ended the lookup with SIGKILL, exit status 137, 4 runs of 4.
        assertEquals(PanelPower.Probe.KILLED, PanelPower.probeResult(137, "ids=[4627039422300187648]\n"))
        assertEquals(PanelPower.Probe.KILLED, PanelPower.probeResult(134, ""))
        // One that hung has no exit status.
        assertEquals(PanelPower.Probe.KILLED, PanelPower.probeResult(null, ""))
        assertFalse(PanelPower.mayUseDisplayControl(PanelPower.Probe.KILLED))
    }

    @Test
    fun onlyAChildThatFoundThePanelsLetsTheHelperLookThemUp() {
        assertEquals(PanelPower.Probe.SAFE, PanelPower.probeResult(0, "${PanelPower.PROBE_OK} 1\n"))
        assertEquals(PanelPower.Probe.SAFE, PanelPower.probeResult(0, "some warning\n${PanelPower.PROBE_OK} 2\n"))
        assertTrue(PanelPower.mayUseDisplayControl(PanelPower.Probe.SAFE))
        // Ended well but said nothing, or failed: the helper would fail the same way.
        assertEquals(PanelPower.Probe.FAILED, PanelPower.probeResult(0, ""))
        assertEquals(PanelPower.Probe.FAILED, PanelPower.probeResult(1, "no panel tokens: NoSuchMethodException\n"))
        assertEquals(PanelPower.Probe.FAILED, PanelPower.probeResult(1, "${PanelPower.PROBE_OK} 0\n"))
        assertFalse(PanelPower.mayUseDisplayControl(PanelPower.Probe.FAILED))
    }

    @Test
    fun aProbeIsRememberedForTheRestOfTheBoot() {
        for (probe in PanelPower.Probe.entries) {
            val record = PanelPower.probeRecord(boot, 36, probe)
            assertEquals(probe, PanelPower.parseProbeRecord(record, boot, 36))
        }
    }

    @Test
    fun aProbeFromAnotherBootOrAndroidIsForgotten() {
        val record = PanelPower.probeRecord(boot, 36, PanelPower.Probe.KILLED)
        assertNull(PanelPower.parseProbeRecord(record, "another-boot", 36))
        assertNull(PanelPower.parseProbeRecord(record, boot, 37))
        assertNull(PanelPower.parseProbeRecord(record, null, 36))
        assertNull(PanelPower.parseProbeRecord(record, "", 36))
        assertNull(PanelPower.parseProbeRecord(null, boot, 36))
        assertNull(PanelPower.parseProbeRecord("$boot 36 MAYBE", boot, 36))
        assertNull(PanelPower.parseProbeRecord("garbage", boot, 36))
    }

    @Test
    fun aChildEndedBySigkillIsSeenAsKilledAndTheCallerLives() {
        // The real thing on a POSIX shell: the child kills itself as ColorOS killed the probe.
        assumeTrue(File("/bin/sh").canExecute())
        val (exit, output) = PanelProbe.runChild(listOf("/bin/sh", "-c", "echo ids=[1]; kill -9 \$\$"), emptyMap(), 5_000)
        assertEquals(137, exit)
        assertEquals(PanelPower.Probe.KILLED, PanelPower.probeResult(exit, output))
    }

    @Test
    fun aChildThatFindsThePanelsIsSafe() {
        assumeTrue(File("/bin/sh").canExecute())
        val (exit, output) = PanelProbe.runChild(
            listOf("/bin/sh", "-c", "echo \"\$PROBE_WORD 1\""),
            mapOf("PROBE_WORD" to PanelPower.PROBE_OK),
            5_000,
        )
        assertEquals(0, exit)
        assertEquals(PanelPower.Probe.SAFE, PanelPower.probeResult(exit, output))
    }

    @Test
    fun aChildThatHangsIsStoppedAndCountsAsKilled() {
        assumeTrue(File("/bin/sh").canExecute())
        val started = System.nanoTime()
        val (exit, _) = PanelProbe.runChild(listOf("/bin/sh", "-c", "sleep 30"), emptyMap(), 300)
        assertNull(exit)
        assertTrue((System.nanoTime() - started) / 1_000_000 < 10_000)
    }

    @Test
    fun aChildThatCantStartFails() {
        val (exit, output) = PanelProbe.runChild(listOf("/no/such/app_process"), emptyMap(), 1_000)
        assertEquals(PanelPower.Probe.FAILED, PanelPower.probeResult(exit, output))
    }
}
