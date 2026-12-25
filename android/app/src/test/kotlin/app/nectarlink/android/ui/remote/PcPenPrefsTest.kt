// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.input.pointer.PointerType
import app.nectarlink.core.PenContact
import app.nectarlink.core.PenSample
import app.nectarlink.core.PenTool
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The stylus settings (#1247): what they send, how they're kept, the hint, palms and zoomed fingers. */
class PcPenPrefsTest {
    private val tolerance = 0.0001f

    private class MemoryStore : PcPenPrefs.Store {
        val strings = mutableMapOf<String, String>()
        val booleans = mutableMapOf<String, Boolean>()
        override fun getString(key: String): String? = strings[key]
        override fun putString(key: String, value: String) {
            strings[key] = value
        }
        override fun getBoolean(key: String, default: Boolean): Boolean = booleans[key] ?: default
        override fun putBoolean(key: String, value: Boolean) {
            booleans[key] = value
        }
    }

    private fun sample(
        contact: PenContact = PenContact.TOUCH,
        tool: PenTool = PenTool.PEN,
        pressure: Float = 0.5f,
        buttons: UByte = 0u,
    ) = PenSample(
        x = 0.4f,
        y = 0.6f,
        contact = contact,
        tool = tool,
        pressure = pressure,
        tiltX = 12f,
        tiltY = -8f,
        buttons = buttons,
        timeUs = 5_000_000uL,
    )

    @Test
    fun aNewPhoneUsesThePenWithItsButtonAndNormalPressure() {
        assertEquals(StylusPrefs(), PcPenPrefs.load(MemoryStore()))
        assertTrue(StylusPrefs().useAsPen)
        assertEquals(StylusSideButton.Pen, StylusPrefs().sideButton)
        assertEquals(PressureFeel.Normal, StylusPrefs().pressureFeel)
    }

    @Test
    fun choicesAreKeptAndUnknownOnesFallBack() {
        for (button in StylusSideButton.entries) {
            assertEquals(button, PcPenPrefs.decodeButton(PcPenPrefs.encode(button)))
        }
        for (feel in PressureFeel.entries) {
            assertEquals(feel, PcPenPrefs.decodeFeel(PcPenPrefs.encode(feel)))
        }
        assertEquals(StylusSideButton.Pen, PcPenPrefs.decodeButton("barrel"))
        assertEquals(PressureFeel.Normal, PcPenPrefs.decodeFeel(null))

        val store = MemoryStore()
        store.putBoolean("stylus_use_as_pen", false)
        store.putString("stylus_side_button", PcPenPrefs.encode(StylusSideButton.Eraser))
        store.putString("stylus_pressure_feel", PcPenPrefs.encode(PressureFeel.Firm))
        assertEquals(StylusPrefs(false, StylusSideButton.Eraser, PressureFeel.Firm), PcPenPrefs.load(store))
    }

    @Test
    fun theHintShowsOnce() {
        val store = MemoryStore()
        assertTrue(PcPenPrefs.takePenHint(store))
        assertFalse(PcPenPrefs.takePenHint(store))
    }

    @Test
    fun aStylusSeenOnceStaysSeen() {
        val store = MemoryStore()
        assertFalse(store.getBoolean("stylus_seen", false))
        PcPenPrefs.markStylusSeen(store)
        PcPenPrefs.markStylusSeen(store)
        assertTrue(store.getBoolean("stylus_seen", false))
    }

    @Test
    fun thePenButtonGoesAsItIs() {
        val held = sample(buttons = 2u)
        assertEquals(held, PenMath.withPrefs(held, StylusPrefs()))
    }

    @Test
    fun theSideButtonAsAnEraserErasesWhileHeld() {
        val prefs = StylusPrefs(sideButton = StylusSideButton.Eraser)
        for (buttons in listOf<UByte>(1u, 2u, 3u)) {
            val erasing = PenMath.withPrefs(sample(buttons = buttons), prefs)
            assertEquals(PenTool.ERASER, erasing.tool)
            assertEquals(0.toUByte(), erasing.buttons)
            assertEquals(0.5f, erasing.pressure, tolerance)
        }
        val hovering = PenMath.withPrefs(sample(contact = PenContact.HOVER, pressure = 0f, buttons = 1u), prefs)
        assertEquals(PenTool.ERASER, hovering.tool)
        assertEquals(PenContact.HOVER, hovering.contact)

        assertEquals("no button held, the pen draws", PenTool.PEN, PenMath.withPrefs(sample(), prefs).tool)
    }

    @Test
    fun thePensOwnEraserEndErasesWhateverTheSetting() {
        val tail = sample(tool = PenTool.ERASER)
        assertEquals(PenTool.ERASER, PenMath.withPrefs(tail, StylusPrefs()).tool)
        assertEquals(PenTool.ERASER, PenMath.withPrefs(tail, StylusPrefs(sideButton = StylusSideButton.Eraser)).tool)
    }

    @Test
    fun softReachesFullPressureSoonerAndFirmLater() {
        val half = 0.5f
        val soft = PenMath.pressureFeel(half, PressureFeel.Soft)
        val firm = PenMath.pressureFeel(half, PressureFeel.Firm)
        assertEquals(half, PenMath.pressureFeel(half, PressureFeel.Normal), tolerance)
        assertTrue(soft > half)
        assertTrue(firm < half)
        assertEquals(Math.pow(0.5, 0.7).toFloat(), soft, tolerance)
        assertEquals(Math.pow(0.5, 1.4).toFloat(), firm, tolerance)
        for (feel in PressureFeel.entries) {
            assertEquals(0f, PenMath.pressureFeel(0f, feel), tolerance)
            assertEquals(1f, PenMath.pressureFeel(1f, feel), tolerance)
            assertEquals(1f, PenMath.pressureFeel(3f, feel), tolerance)
            assertEquals(0f, PenMath.pressureFeel(Float.NaN, feel), tolerance)
        }
    }

    @Test
    fun theFeelChangesOnlyATouchingPensPressure() {
        val firm = StylusPrefs(pressureFeel = PressureFeel.Firm)
        val touching = PenMath.withPrefs(sample(pressure = 0.5f), firm)
        assertEquals(Math.pow(0.5, 1.4).toFloat(), touching.pressure, tolerance)
        val hovering = sample(contact = PenContact.HOVER, pressure = 0f)
        assertEquals(hovering, PenMath.withPrefs(hovering, firm))
    }

    @Test
    fun theHintSaysWhatThisPcAndPhoneNeed() {
        assertEquals(listOf(PenMath.HintLine.Pressure), PenMath.hintLines("linux", airCommand = false))
        assertEquals(
            listOf(PenMath.HintLine.Pressure, PenMath.HintLine.Krita),
            PenMath.hintLines("windows", airCommand = false),
        )
        assertEquals(
            listOf(PenMath.HintLine.Pressure, PenMath.HintLine.AirCommand),
            PenMath.hintLines("linux", airCommand = true),
        )
        assertEquals(
            listOf(PenMath.HintLine.Pressure, PenMath.HintLine.Krita, PenMath.HintLine.AirCommand),
            PenMath.hintLines("Windows", airCommand = true),
        )
        assertEquals(listOf(PenMath.HintLine.Pressure), PenMath.hintLines("", airCommand = false))
    }

    @Test
    fun aPalmOnTheControlsIsIgnoredButThePenTapsThem() {
        val pen = PenTracker()
        pen.moved(sample(contact = PenContact.HOVER, pressure = 0f))
        assertTrue(pen.blocksControlTouch(PointerType.Touch, penTaken = true, now = 1_000))
        assertFalse(pen.blocksControlTouch(PointerType.Stylus, penTaken = true, now = 1_000))
        assertFalse(pen.blocksControlTouch(PointerType.Eraser, penTaken = true, now = 1_000))
        assertFalse("the stylus is a finger", pen.blocksControlTouch(PointerType.Touch, penTaken = false, now = 1_000))

        pen.away(now = 2_000)
        assertTrue(pen.blocksControlTouch(PointerType.Touch, penTaken = true, now = 2_000 + PenMath.FINGERS_BLOCKED_MS - 1))
        assertFalse(pen.blocksControlTouch(PointerType.Touch, penTaken = true, now = 2_000 + PenMath.FINGERS_BLOCKED_MS))
    }

    @Test
    fun aPalmIsNeverBlockedWithoutAPen() {
        assertFalse(PenTracker().blocksControlTouch(PointerType.Touch, penTaken = true, now = 1_000))
    }

    @Test
    fun drawingZoomedInTwoFingersMoveTheViewNotTheCanvas() {
        val slop = 8f
        assertEquals(TwoFingerKind.Scroll, decideTwoFingerKind(0f, 20f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Zoom, decideTwoFingerKind(0f, 20f, slop, viewOnly = true))
        assertEquals(TwoFingerKind.Zoom, decideTwoFingerKind(20f, 0f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Zoom, decideTwoFingerKind(20f, 0f, slop, viewOnly = true))
        assertEquals(TwoFingerKind.Undecided, decideTwoFingerKind(2f, 2f, slop, viewOnly = true))
        assertEquals(TwoFingerKind.Undecided, decideTwoFingerKind(2f, 2f, slop, viewOnly = false))
    }
}
