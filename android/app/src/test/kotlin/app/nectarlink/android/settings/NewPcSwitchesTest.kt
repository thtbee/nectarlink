// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.app.Application
import android.content.Context
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.mirror.MirrorAsk
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** What a PC paired after an import starts with: never more than without one (#1709). */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class NewPcSwitchesTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val turnedOff = mutableListOf<Pair<String, String>>()

    @Before
    fun clean() {
        context.getSharedPreferences(NewPcSwitches.PREFS, 0).edit().clear().commit()
        for (pc in listOf("paired", "new", "again")) {
            ClipboardPeers.setShared(context, pc, true)
            MirrorAsk.set(context, pc, false)
        }
    }

    private fun settle(vararg pcs: String, replaced: Map<String, String> = emptyMap()) =
        NewPcSwitches.settle(context, pcs.toList(), replaced) { pc, switch -> turnedOff += pc to switch }

    private fun bringIn() {
        val switches = listOf("photos", "mic", NewPcSwitches.SHARE_CLIPBOARD).associate { CopiedSettings.byKey("newPc.$it")!! to false as Any }
        val ask = CopiedSettings.byKey("newPc.${NewPcSwitches.ASK_FOR_SCREEN}")!! to true
        assertTrue(SettingsImport.begin(context, switches + ask))
    }

    @Test
    fun `a PC paired later starts with them, one already paired keeps its own`() {
        assertFalse(settle("paired"))
        bringIn()
        assertFalse(settle("paired"))
        assertTrue(settle("paired", "new"))
        assertEquals(setOf("new" to "photos", "new" to "mic"), turnedOff.toSet())
        assertFalse(ClipboardPeers.shares(context, "new"))
        assertTrue(MirrorAsk.isOn(context, "new"))
        assertTrue(ClipboardPeers.shares(context, "paired"))
        assertFalse(MirrorAsk.isOn(context, "paired"))
        // Once: what the user turns back on stays on.
        turnedOff.clear()
        assertFalse(settle("paired", "new"))
        assertTrue(turnedOff.isEmpty())
    }

    @Test
    fun `without an import a new PC starts as it always has`() {
        settle()
        assertFalse(settle("new"))
        assertTrue(turnedOff.isEmpty())
        assertTrue(ClipboardPeers.shares(context, "new"))
    }

    @Test
    fun `a PC that didn't get them all gets them the next time`() {
        settle()
        bringIn()
        NewPcSwitches.settle(context, listOf("new"), emptyMap()) { _, _ -> error("the core stopped") }
        assertTrue(settle("new"))
        assertEquals(setOf("new" to "photos", "new" to "mic"), turnedOff.toSet())
    }

    @Test
    fun `a PC paired again after a reinstall keeps what it had, one unpaired and paired anew doesn't`() {
        settle("paired")
        bringIn()
        assertFalse(settle("again", replaced = mapOf("paired" to "again")))
        assertTrue(turnedOff.isEmpty())
        assertFalse(settle())
        assertTrue(settle("again", replaced = mapOf("paired" to "again")))
    }
}
