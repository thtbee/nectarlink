// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import android.content.Context
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.mirror.MirrorAsk
import app.nectarlink.android.ui.home.HomeDeviceKind
import app.nectarlink.android.ui.home.HomeLayoutStore
import app.nectarlink.android.ui.remote.PcControlMode
import app.nectarlink.android.ui.remote.PcControlModePrefs
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.widget.Widgets
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** What the phone keeps for a PC goes along when that PC is paired again under a new ID. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class KeptForPcTest {
    private val context: Context get() = RuntimeEnvironment.getApplication()

    /** Stores with a PC in them that don't go through [KeptForPc], and why. */
    private val others = mapOf(
        "banking/AssistOnDemand.kt" to "keeps switches only, the same for every PC",
        "clipboard/SendActivity.kt" to "keeps a token of its own; the PC is the one a tap sends to",
        "elevated/Elevated.kt" to "about the helper, for every PC",
        "mirror/AppManage.kt" to "goes off: managing apps is allowed again by hand",
        "mirror/ScreenNotice.kt" to "which PCs were named today",
        "mirror/SoftKeyboardHider.kt" to "a switch, the same for every PC",
        "notifications/PermissionAsks.kt" to "what a PC asked for: it asks again",
        "service/PcAutoStart.kt" to "goes off: starting without asking is allowed again by hand",
        "settings/CopiedSettings.kt" to "the settings of a file, for no PC in particular",
        "settings/NewPcSwitches.kt" to "gets the new IDs in settle",
        "ui/remote/PhysicalGamepad.kt" to "the same for every PC",
        "unlock/LinuxUnlockKeys.kt" to "unlocking is set up again by hand",
        "unlock/PromptKeys.kt" to "administrator prompts are set up again by hand",
        "unlock/UnlockKeys.kt" to "unlocking is set up again by hand",
    )

    /** The stores [KeptForPc] moves, by the object it calls. */
    private val moved = mapOf(
        "clipboard/ClipboardPeers.kt" to "ClipboardPeers.move(",
        "mirror/MirrorAsk.kt" to "MirrorAsk.move(",
        "mirror/PcSoundVolume.kt" to "PcSoundVolume.move(",
        "ui/Preferences.kt" to "Preferences.moveHomeDevice(",
        "ui/home/HomeLayoutStore.kt" to "HomeLayoutStore.moveDevice(",
        "ui/remote/MouseModeMath.kt" to "PcControlModePrefs.move(",
        "ui/remote/ScreenControls.kt" to "ScreenControlsPrefs.move(",
        "ui/remote/pages/PagesStore.kt" to "PagesStore.move(",
        "widget/Widgets.kt" to "Widgets.movePcs(",
    )

    @Test
    fun everyStoreWithAPcInItGoesAlongOrSaysWhyNot() {
        val app = listOf(File("src/main/kotlin"), File("app/src/main/kotlin")).first { it.isDirectory }
            .resolve("app/nectarlink/android")
        fun code(file: File) = file.readLines()
            .filterNot { line -> line.trimStart().let { it.startsWith("//") || it.startsWith("*") || it.startsWith("/*") } }
            .joinToString("\n")
        val saves = Regex("""getSharedPreferences\(|: SharedPreferences""")
        val names = Regex("""\b(pcId|deviceId|pcs)\b|\bpc: String\b""")
        val stores = app.walkTopDown().filter { it.extension == "kt" }
            .filter { file -> code(file).let { saves.containsMatchIn(it) && names.containsMatchIn(it) } }
            .map { it.relativeTo(app).invariantSeparatorsPath }.toSortedSet()
        assertTrue("the stores weren't found: $stores", stores.size > 15)

        assertEquals(
            "a store with a PC in it has to move in KeptForPc, or be named here with the reason why not",
            (moved.keys + others.keys).toSortedSet(),
            stores,
        )
        val list = code(app.resolve("core/KeptForPc.kt"))
        assertEquals(emptyList<String>(), moved.values.filterNot { it in list })
    }

    @Test
    fun aPcPairedAgainKeepsWhatWasChosenForIt() {
        MirrorAsk.set(context, "old", true)
        ClipboardPeers.setShared(context, "old", false)
        PcControlModePrefs.set(context, "old", PcControlMode.Mouse)
        PagesStore(context).setLastPage("old", "deck")
        val layout = HomeLayoutStore.startingLayout(context, HomeDeviceKind.PC).copy(columns = 1)
        HomeLayoutStore.save(context, "old", HomeDeviceKind.PC, layout)
        Widgets.choosePc(context, 7, "old")
        // Chosen since for the new one: that stays.
        PagesStore(context).setLastPage("new", "media")

        KeptForPc.move(context, mapOf("old" to "new"))
        KeptForPc.forget(context, "old")

        assertTrue(MirrorAsk.isOn(context, "new"))
        assertTrue(!ClipboardPeers.shares(context, "new"))
        assertEquals(PcControlMode.Mouse, PcControlModePrefs.get(context, "new"))
        assertEquals("media", PagesStore(context).lastPage("new"))
        assertNull(PagesStore(context).lastPage("old"))
        assertEquals(1, HomeLayoutStore.flow(context, "new", HomeDeviceKind.PC).value.columns)
        assertEquals("new", Widgets.pickedPc(context, 7))
    }
}
