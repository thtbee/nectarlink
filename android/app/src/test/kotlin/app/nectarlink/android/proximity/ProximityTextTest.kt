// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.proximity

import app.nectarlink.android.R
import app.nectarlink.core.ProximityLevel
import app.nectarlink.core.ProximityView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ProximityTextTest {
    @Test
    fun `legacy PCs require an explicit network choice without changing existing limits`() {
        for (beacon in listOf(null, "broadcasting")) {
            val choices = levelChoices(34, true, beacon, deskMeasured = true, pcSupportsProximity = false)
            assertFalse(choices.room || choices.desk)
            assertTrue(choices.needsNetworkChoice(PROXIMITY_OFF))
            assertFalse(choices.needsNetworkChoice(PROXIMITY_OFF.copy(level = ProximityLevel.NETWORK)))
            assertFalse(choices.needsNetworkChoice(PROXIMITY_OFF.copy(control = true)))
            assertEquals(ProximityLevel.DESK, levelTurningOn(ProximityLevel.DESK, choices))
        }
    }

    private fun view(state: String, reason: String?, overrideUntilMs: ULong? = null, pcBeacon: String? = "broadcasting") =
        ProximityView(
            state = state,
            reason = reason,
            level = ProximityLevel.ROOM,
            notify = true,
            control = false,
            clipboard = false,
            overrideUntilMs = overrideUntilMs,
            rssiDbm = null,
            pcBeacon = pcBeacon,
            scanning = true,
            notificationsHeld = state != "near",
        )

    @Test
    fun `the status line says near, away, why it can't tell, or until when it counts as near`() {
        assertEquals(ProximityStatus(R.string.proximity_status_near, StatusArg.PC_NAME), proximityStatus(view("near", "ble")))
        assertEquals(ProximityStatus(R.string.proximity_status_near, StatusArg.PC_NAME), proximityStatus(view("near", "usb")))
        assertEquals(ProximityStatus(R.string.proximity_status_away, StatusArg.PC_NAME), proximityStatus(view("away", "not_heard")))
        assertEquals(ProximityStatus(R.string.proximity_status_away, StatusArg.PC_NAME), proximityStatus(view("away", "relay")))
        assertEquals(ProximityStatus(R.string.proximity_status_bt_off, StatusArg.NONE), proximityStatus(view("unknown", "bt_off")))
        assertEquals(
            ProximityStatus(R.string.proximity_status_no_permission, StatusArg.NONE),
            proximityStatus(view("unknown", "no_permission")),
        )
        assertEquals(
            ProximityStatus(R.string.proximity_status_pc_no_beacon, StatusArg.PC_NAME),
            proximityStatus(view("unknown", "pc_no_beacon")),
        )
        // "I'm at <PC>": until when, rather than just "near".
        val atPc = view("near", "override", overrideUntilMs = 1_700_000_000_000uL)
        assertEquals(ProximityStatus(R.string.proximity_status_override, StatusArg.UNTIL_TIME), proximityStatus(atPc))
        assertTrue(counting(atPc))
        assertFalse(counting(view("near", "ble")))
    }

    @Test
    fun `I'm at is offered only while away or can't tell`() {
        assertTrue(offersImAt(view("away", "not_heard")))
        assertTrue(offersImAt(view("unknown", "bt_off")))
        assertFalse(offersImAt(view("near", "ble")))
        assertFalse(offersImAt(view("near", "override", overrideUntilMs = 1uL)))
        assertFalse("no verdict yet", offersImAt(null))
    }

    @Test
    fun `the Bluetooth levels need Android 12, Nearby devices and a PC with Bluetooth`() {
        assertEquals(LevelChoices(room = true, desk = false, block = null), levelChoices(34, true, "ready", deskMeasured = false))
        assertEquals(LevelChoices(room = true, desk = true, block = null), levelChoices(34, true, null, deskMeasured = true))
        assertEquals(
            LevelChoices(room = false, desk = false, block = BluetoothBlock.OLD_ANDROID),
            levelChoices(30, true, "ready", deskMeasured = true),
        )
        assertEquals(
            LevelChoices(room = false, desk = false, block = BluetoothBlock.PC_NO_BLUETOOTH),
            levelChoices(34, true, "no_adapter", deskMeasured = true),
        )
        assertEquals(
            LevelChoices(room = false, desk = false, block = BluetoothBlock.NO_PERMISSION),
            levelChoices(34, false, "ready", deskMeasured = true),
        )
        // Bluetooth that's merely off on the PC is a "can't tell", not a reason to grey the levels.
        assertTrue(levelChoices(34, true, "bt_off", deskMeasured = false).room)
        assertTrue("the same network always works", levelChoices(26, false, "no_adapter", false).network)

        assertEquals(R.string.proximity_level_old_android, blockText(BluetoothBlock.OLD_ANDROID))
        assertEquals(R.string.proximity_level_pc_no_bluetooth, blockText(BluetoothBlock.PC_NO_BLUETOOTH))
        assertEquals(R.string.proximity_level_no_permission, blockText(BluetoothBlock.NO_PERMISSION))
    }

    @Test
    fun `turning a limit on where Bluetooth can't check stores the same network`() {
        val oldAndroid = levelChoices(30, false, null, false)
        assertEquals(ProximityLevel.NETWORK, levelTurningOn(ProximityLevel.ROOM, oldAndroid))
        assertEquals(ProximityLevel.NETWORK, levelTurningOn(ProximityLevel.ROOM, levelChoices(34, true, "no_adapter", false)))
        // A missing permission is asked for instead; the level stays.
        assertEquals(ProximityLevel.ROOM, levelTurningOn(ProximityLevel.ROOM, levelChoices(34, false, null, false)))
        assertEquals(ProximityLevel.ROOM, levelTurningOn(ProximityLevel.ROOM, levelChoices(34, true, null, false)))
    }

    @Test
    fun `At the desk counts as the room until it's measured`() {
        val unmeasured = PROXIMITY_OFF.copy(notify = true, level = ProximityLevel.DESK)
        assertEquals(ProximityLevel.ROOM, unmeasured.shownLevel)
        assertEquals(ProximityLevel.DESK, unmeasured.copy(deskEnter = (-62).toShort()).shownLevel)
        assertTrue(unmeasured.anyOn)
        assertFalse(PROXIMITY_OFF.anyOn)
    }

    @Test
    fun `Allow once asks in words for what the PC wants`() {
        assertEquals(R.string.proximity_ask_mirror, allowOnceText("mirror"))
        assertEquals(R.string.proximity_ask_mirror, allowOnceText("app_window"))
        assertEquals(R.string.proximity_ask_mirror, allowOnceText("sound"))
        assertEquals(R.string.proximity_ask_camera, allowOnceText("camera"))
        assertEquals(R.string.proximity_ask_microphone, allowOnceText("microphone"))
        assertEquals(R.string.proximity_ask_photos, allowOnceText("photos"))
        assertEquals(R.string.proximity_ask_texts, allowOnceText("texts"))
        assertEquals(R.string.proximity_ask_dial, allowOnceText("dial"))
        assertEquals(R.string.proximity_ask_storage, allowOnceText("storage"))
        assertEquals(R.string.proximity_ask_photo_delete, allowOnceText("photo_delete"))
        assertEquals(R.string.proximity_ask_phone_toggle, allowOnceText("phone_toggle"))
        assertNull("something this app doesn't know is refused, not asked", allowOnceText("teleport"))
    }

    @Test
    fun `a PC's Ask on phone comes at most once in 10 seconds`() {
        val limiter = RepeatLimiter(ProximitySettingsAsks.REPEAT_MS)
        assertTrue(limiter.allow("a", 1_000))
        assertFalse(limiter.allow("a", 5_000))
        assertTrue("another PC isn't held back", limiter.allow("b", 5_000))
        assertFalse(limiter.allow("a", 10_999))
        assertTrue(limiter.allow("a", 11_000))
    }
}
