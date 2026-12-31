// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.app.Application
import android.content.Context
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.mirror.MirrorAsk
import app.nectarlink.android.mirror.PcInput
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
import java.io.File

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

    /** The settings an older version left on the phone, read as after an update. */
    private fun updatedFrom(asks: Set<String>, known: Set<String>?) {
        context.getSharedPreferences("mirror_ask", 0).edit().clear().putStringSet("pcs", asks).commit()
        context.getSharedPreferences("new_pc_switches", 0).edit().clear().apply { known?.let { putStringSet("known_pcs", it) } }.commit()
        MirrorAsk::class.java.getDeclaredField("loaded").apply { isAccessible = true }.setBoolean(MirrorAsk, false)
    }

    private fun asks(vararg pcs: String) = pcs.filter { MirrorAsk.isOn(context, it) }

    @Test
    fun `PCs paired with 0_1_7 and Nightly 9 keep what they had, whichever it was`() {
        // 0.1.7 kept no list of the PCs it knew; Nightly 9 did.
        for (known in listOf(null, setOf("free", "asking"))) {
            updatedFrom(asks = setOf("asking"), known = known)
            assertFalse("no question before the app has looked", MirrorAsk.mustAsk(context, "free"))
            settle("free", "asking")
            settle("free", "asking")
            assertEquals(listOf("asking"), asks("free", "asking"))
            assertFalse(MirrorAsk.mustAsk(context, "free"))
            // Another PC paired after the update asks, and changes nothing for these.
            settle("free", "asking", "new")
            assertEquals(listOf("asking", "new"), asks("free", "asking", "new"))
        }
    }

    @Test
    fun `a PC reinstalled and paired again after the update keeps what it had`() {
        updatedFrom(asks = setOf("asking"), known = null)
        settle("free", "asking")
        val replaced = mapOf("free" to "free2", "asking" to "asking2")
        MirrorAsk.move(context, replaced)
        settle("free2", "asking2", replaced = replaced)
        assertEquals(listOf("asking2"), asks("free2", "asking2"))
    }

    @Test
    fun `a PC unpaired and paired again within 7 days keeps what it had`() {
        updatedFrom(asks = setOf("asking"), known = setOf("free", "asking"))
        val day = 24 * 60 * 60 * 1000L
        fun at(days: Int, vararg pcs: String) = NewPcSwitches.settle(context, pcs.toList(), emptyMap(), now = 1_000 * day + days * day) { _, _ -> }
        at(0, "free", "asking")
        at(1)
        at(5)
        at(8, "free", "asking")
        assertEquals("7 days since it went, however often the app started", listOf("asking"), asks("free", "asking"))
        at(9, "asking")
        at(17, "free", "asking")
        assertEquals("it went too long ago", listOf("free", "asking"), asks("free", "asking"))
        MirrorAsk.set(context, "free", false)
        at(18, "asking")
        at(17, "free", "asking")
        assertEquals("the clock was put back", listOf("free", "asking"), asks("free", "asking"))
    }

    @Test
    fun `a new PC asks from its first moment until its user says always`() {
        settle("paired")
        assertTrue("before it has its switches", MirrorAsk.mustAsk(context, "new"))
        settle("paired", "new")
        assertTrue(MirrorAsk.isOn(context, "new"))
        MirrorAsk.set(context, "new", false)
        settle("paired", "new")
        assertFalse(MirrorAsk.mustAsk(context, "new"))
    }

    @Test
    fun `a restored phone has no PCs, so each one asks`() {
        settle()
        settle("paired")
        assertTrue(MirrorAsk.isOn(context, "paired"))
    }

    /** Neither a settings file nor anything else that runs by itself turns the asking off. */
    @Test
    fun `only a tap on the phone turns the asking off`() {
        val ask = CopiedSettings.byKey("newPc.${NewPcSwitches.ASK_FOR_SCREEN}")!!
        assertTrue(SettingsImport.begin(context, mapOf(ask to false)))
        context.getSharedPreferences(NewPcSwitches.PREFS, 0).edit().putBoolean(NewPcSwitches.ASK_FOR_SCREEN, false).commit()
        settle()
        settle("new")
        assertTrue(MirrorAsk.isOn(context, "new"))

        val sources = listOf(File("src"), File("app/src"), File("android/app/src")).first { File(it, "main/kotlin").isDirectory }
        val sets = sources.walkTopDown().filter { it.extension == "kt" && "/test" !in it.invariantSeparatorsPath && "/androidTest" !in it.invariantSeparatorsPath }
            .filter { Regex("MirrorAsk\\.set\\(|\"mirror_ask\"").containsMatchIn(it.readText()) }.map { it.name }.toSortedSet()
        assertEquals(
            "the question's two screens, the switch, and what turns it on for a new PC",
            sortedSetOf("AppWindowRequests.kt", "DevicePage.kt", "MirrorAsk.kt", "MirrorRequest.kt", "NewPcSwitches.kt"),
            sets,
        )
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
    fun `without an import a new PC only has to ask for the screen`() {
        settle()
        assertFalse(settle("new"))
        assertTrue(turnedOff.isEmpty())
        assertTrue(ClipboardPeers.shares(context, "new"))
        assertTrue(MirrorAsk.isOn(context, "new"))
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
    fun `Always allow stays when a new PC's switches need another try`() {
        settle()
        bringIn()
        NewPcSwitches.settle(context, listOf("new"), emptyMap()) { _, _ -> error("the core stopped") }
        assertTrue(MirrorAsk.isOn(context, "new"))
        MirrorAsk.set(context, "new", false)
        assertFalse(MirrorAsk.mustAsk(context, "new"))
        assertTrue(settle("new"))
        assertFalse(MirrorAsk.isOn(context, "new"))
    }

    @Test
    fun `a new PC's mouse waits from its first moment too`() {
        settle("paired")
        assertFalse(PcInput.mayControl(context, "new"))
        assertTrue(PcInput.mayControl(context, "paired"))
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
