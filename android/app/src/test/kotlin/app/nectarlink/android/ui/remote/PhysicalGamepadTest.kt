// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.view.InputDevice
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.InputDeviceBuilder
import kotlin.math.abs

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhysicalGamepadTest {

    private fun fakeGamepad(
        id: Int = 7,
        name: String = "Backbone One",
        sources: Int = InputDevice.SOURCE_GAMEPAD or InputDevice.SOURCE_JOYSTICK or InputDevice.SOURCE_DPAD,
        includeZ: Boolean = true,
        includeRx: Boolean = false,
        flatStick: Float = 0.05f,
        triggerMin: Float = 0f,
    ): InputDevice {
        val builder = InputDeviceBuilder.newBuilder()
            .setId(id)
            .setName(name)
            .setSources(sources)
            .addMotionRange(MotionEvent.AXIS_X, InputDevice.SOURCE_JOYSTICK, -1f, 1f, flatStick, 0f, 0f)
            .addMotionRange(MotionEvent.AXIS_Y, InputDevice.SOURCE_JOYSTICK, -1f, 1f, flatStick, 0f, 0f)
            .addMotionRange(MotionEvent.AXIS_HAT_X, InputDevice.SOURCE_JOYSTICK, -1f, 1f, 0f, 0f, 0f)
            .addMotionRange(MotionEvent.AXIS_HAT_Y, InputDevice.SOURCE_JOYSTICK, -1f, 1f, 0f, 0f, 0f)
            .addMotionRange(MotionEvent.AXIS_LTRIGGER, InputDevice.SOURCE_JOYSTICK, triggerMin, 1f, 0f, 0f, 0f)
            .addMotionRange(MotionEvent.AXIS_RTRIGGER, InputDevice.SOURCE_JOYSTICK, triggerMin, 1f, 0f, 0f, 0f)
        if (includeZ) {
            builder
                .addMotionRange(MotionEvent.AXIS_Z, InputDevice.SOURCE_JOYSTICK, -1f, 1f, flatStick, 0f, 0f)
                .addMotionRange(MotionEvent.AXIS_RZ, InputDevice.SOURCE_JOYSTICK, -1f, 1f, flatStick, 0f, 0f)
        }
        if (includeRx) {
            builder
                .addMotionRange(MotionEvent.AXIS_RX, InputDevice.SOURCE_JOYSTICK, -1f, 1f, flatStick, 0f, 0f)
                .addMotionRange(MotionEvent.AXIS_RY, InputDevice.SOURCE_JOYSTICK, -1f, 1f, flatStick, 0f, 0f)
        }
        return builder.build()
    }

    private fun keyEvent(
        action: Int,
        keyCode: Int,
        deviceId: Int = 7,
        source: Int = InputDevice.SOURCE_GAMEPAD,
        repeat: Int = 0,
    ): KeyEvent = KeyEvent(
        /* downTime = */ 100L,
        /* eventTime = */ 100L,
        action,
        keyCode,
        repeat,
        /* metaState = */ 0,
        deviceId,
        /* scancode = */ 0,
        /* flags = */ 0,
        source,
    )

    private fun joystickMotion(
        deviceId: Int = 7,
        source: Int = InputDevice.SOURCE_JOYSTICK,
        axes: Map<Int, Float>,
    ): MotionEvent {
        val props = arrayOf(MotionEvent.PointerProperties().apply { id = 0 })
        val coords = arrayOf(
            MotionEvent.PointerCoords().apply {
                for ((axis, value) in axes) {
                    setAxisValue(axis, value)
                }
            },
        )
        return MotionEvent.obtain(
            /* downTime = */ 100L,
            /* eventTime = */ 100L,
            MotionEvent.ACTION_MOVE,
            /* pointerCount = */ 1,
            props,
            coords,
            /* metaState = */ 0,
            /* buttonState = */ 0,
            /* xPrecision = */ 1f,
            /* yPrecision = */ 1f,
            deviceId,
            /* edgeFlags = */ 0,
            source,
            /* flags = */ 0,
        )
    }

    @Test
    fun detectsPhysicalGamepadsAndIgnoresKeyboardsTouchAndVirtualDevices() {
        val pad = fakeGamepad(id = 7)
        val keyboard = InputDeviceBuilder.newBuilder()
            .setId(8)
            .setName("Bluetooth Keyboard")
            .setSources(InputDevice.SOURCE_KEYBOARD)
            .build()
        val touchscreen = InputDeviceBuilder.newBuilder()
            .setId(9)
            .setName("Touchscreen")
            .setSources(InputDevice.SOURCE_TOUCHSCREEN)
            .build()
        val virtualPad = InputDeviceBuilder.newBuilder()
            .setId(KeyCharacterMap.VIRTUAL_KEYBOARD)
            .setName("Virtual")
            .setSources(InputDevice.SOURCE_GAMEPAD)
            .build()

        assertTrue(PhysicalGamepadMapper.isGamepadDevice(pad))
        assertFalse(PhysicalGamepadMapper.isGamepadDevice(keyboard))
        assertFalse(PhysicalGamepadMapper.isGamepadDevice(touchscreen))
        assertFalse(PhysicalGamepadMapper.isGamepadDevice(virtualPad))
        assertFalse(PhysicalGamepadMapper.isGamepadDevice(null))
    }

    @Test
    fun mapsAllStandardGamepadButtonsAndConsumesRepeats() {
        val pad = fakeGamepad(id = 7)
        val tracker = PhysicalGamepadTracker { if (it == 7) pad else null }
        tracker.onDeviceAdded(7)

        val cases = listOf(
            KeyEvent.KEYCODE_BUTTON_A to PadSnapshot.A,
            KeyEvent.KEYCODE_BUTTON_B to PadSnapshot.B,
            KeyEvent.KEYCODE_BUTTON_X to PadSnapshot.X,
            KeyEvent.KEYCODE_BUTTON_Y to PadSnapshot.Y,
            KeyEvent.KEYCODE_BUTTON_L1 to PadSnapshot.LB,
            KeyEvent.KEYCODE_BUTTON_R1 to PadSnapshot.RB,
            KeyEvent.KEYCODE_BUTTON_THUMBL to PadSnapshot.LTHUMB,
            KeyEvent.KEYCODE_BUTTON_THUMBR to PadSnapshot.RTHUMB,
            KeyEvent.KEYCODE_BUTTON_START to PadSnapshot.START,
            KeyEvent.KEYCODE_BUTTON_SELECT to PadSnapshot.BACK,
            KeyEvent.KEYCODE_BUTTON_MODE to PadSnapshot.GUIDE,
        )

        for ((keyCode, bit) in cases) {
            val down = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, keyCode))
            assertTrue("keyCode=$keyCode should be consumed", down.consumed)
            assertTrue("keyCode=$keyCode should change snapshot", down.changed)
            assertTrue("keyCode=$keyCode should mark buttons changed", down.urgent)
            assertEquals(bit, down.snapshot.buttons)

            // Key repeat is consumed without triggering a redundant state change.
            val repeat = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, keyCode, repeat = 1))
            assertTrue(repeat.consumed)
            assertFalse(repeat.changed)
            assertTrue(repeat.activeInput)

            val up = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_UP, keyCode))
            assertTrue(up.consumed)
            assertTrue(up.changed)
            assertEquals(0, up.snapshot.buttons)
        }
    }

    @Test
    fun gamepadBackMapsToBackWithoutClosingScreenWhileSystemBackPassesThrough() {
        val pad = fakeGamepad(id = 7)
        val tracker = PhysicalGamepadTracker { if (it == 7) pad else null }
        tracker.onDeviceAdded(7)

        // Physical controller Back button (e.g. controllers emitting KEYCODE_BACK instead of SELECT).
        val padBackDown = tracker.onKeyEvent(
            keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK, deviceId = 7, source = InputDevice.SOURCE_KEYBOARD),
        )
        assertTrue(padBackDown.consumed)
        assertEquals(PadSnapshot.BACK, padBackDown.snapshot.buttons)

        val padBackUp = tracker.onKeyEvent(
            keyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_BACK, deviceId = 7, source = InputDevice.SOURCE_KEYBOARD),
        )
        assertTrue(padBackUp.consumed)
        assertEquals(0, padBackUp.snapshot.buttons)

        // Phone system navigation Back (virtual device -1) must NOT be consumed.
        val systemBack = tracker.onKeyEvent(
            keyEvent(
                KeyEvent.ACTION_DOWN,
                KeyEvent.KEYCODE_BACK,
                deviceId = KeyCharacterMap.VIRTUAL_KEYBOARD,
                source = InputDevice.SOURCE_KEYBOARD,
            ),
        )
        assertFalse(systemBack.consumed)
        assertEquals(0, systemBack.snapshot.buttons)

        // Volume keys from the controller must pass through to Android.
        val volUp = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_VOLUME_UP, deviceId = 7))
        assertFalse(volUp.consumed)
    }

    @Test
    fun androidKeepsBackFromAndroid13OnlyForAControllerWithThatKey() {
        assertTrue(PhysicalGamepadMapper.backIsAndroids(sdk = 33, hasBackKey = true))
        assertTrue(PhysicalGamepadMapper.backIsAndroids(sdk = 37, hasBackKey = true))
        assertFalse(PhysicalGamepadMapper.backIsAndroids(sdk = 32, hasBackKey = true))
        assertFalse(PhysicalGamepadMapper.backIsAndroids(sdk = 37, hasBackKey = false))
    }

    @Test
    fun aBackAndroidKeptIsPressedOnTheActiveController() {
        val pad = fakeGamepad(id = 7)
        val tracker = PhysicalGamepadTracker { if (it == 7) pad else null }
        assertNull("no controller", tracker.setBack(true))

        tracker.onDeviceAdded(7)
        tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_A, deviceId = 7))
        assertEquals(PadSnapshot.A or PadSnapshot.BACK, tracker.setBack(true)?.buttons)
        assertNull("already held", tracker.setBack(true))
        assertEquals(PadSnapshot.A, tracker.setBack(false)?.buttons)
        assertEquals(PadSnapshot.A, tracker.snapshot.buttons)
    }

    @Test
    fun mapsSticksWithYInversionAndDeadZones() {
        val pad = fakeGamepad(id = 7, flatStick = 0.15f)
        val tracker = PhysicalGamepadTracker { if (it == 7) pad else null }
        tracker.onDeviceAdded(7)

        // Within device's 0.15 flat dead zone: centred.
        val inside = joystickMotion(axes = mapOf(MotionEvent.AXIS_X to 0.10f, MotionEvent.AXIS_Y to -0.10f))
        val insideRes = tracker.onGenericMotionEvent(inside)
        inside.recycle()
        assertTrue(insideRes.consumed)
        assertEquals(0, insideRes.snapshot.lx)
        assertEquals(0, insideRes.snapshot.ly)
        assertFalse(insideRes.activeInput)

        // Full right + full up (Android Y = -1 -> XInput ly = +32767); right stick left + down.
        val moved = joystickMotion(
            axes = mapOf(
                MotionEvent.AXIS_X to 1f,
                MotionEvent.AXIS_Y to 0f,
                MotionEvent.AXIS_Z to 0f,
                MotionEvent.AXIS_RZ to 1f,
            ),
        )
        val movedRes = tracker.onGenericMotionEvent(moved)
        moved.recycle()
        assertTrue(movedRes.consumed)
        assertTrue(movedRes.changed)
        assertTrue(movedRes.activeInput)
        assertEquals(32767, movedRes.snapshot.lx)
        assertEquals(0, movedRes.snapshot.ly)
        assertEquals(0, movedRes.snapshot.rx)
        assertEquals(-32767, movedRes.snapshot.ry)

        // Push left stick up (Android Y = -1) -> XInput +32767.
        val up = joystickMotion(axes = mapOf(MotionEvent.AXIS_Y to -1f))
        val upRes = tracker.onGenericMotionEvent(up)
        up.recycle()
        assertEquals(32767, upRes.snapshot.ly)

        // NaN / Infinity safety.
        assertEquals(0 to 0, PhysicalGamepadMapper.mapStick(Float.NaN, 1f))
        assertEquals(0 to 0, PhysicalGamepadMapper.mapStick(Float.POSITIVE_INFINITY, 0f))
    }

    @Test
    fun rightStickFallsBackToRxRyOnlyWhenZAndRzAreAbsent() {
        // Controller with only AXIS_RX / AXIS_RY (no AXIS_Z / AXIS_RZ): fallback activates.
        val rxOnlyPad = fakeGamepad(id = 10, includeZ = false, includeRx = true)
        val rxTracker = PhysicalGamepadTracker { if (it == 10) rxOnlyPad else null }
        rxTracker.onDeviceAdded(10)
        val ev1 = joystickMotion(deviceId = 10, axes = mapOf(MotionEvent.AXIS_RX to 1f, MotionEvent.AXIS_RY to -1f))
        val res1 = rxTracker.onGenericMotionEvent(ev1)
        ev1.recycle()
        assertTrue(abs(res1.snapshot.rx - 23170) <= 2)
        assertTrue(abs(res1.snapshot.ry - 23170) <= 2)

        // DualShock-style controller declaring BOTH Z/RZ and RX/RY: RX/RY must NOT move the right stick.
        val ds4Pad = fakeGamepad(id = 11, includeZ = true, includeRx = true)
        val ds4Tracker = PhysicalGamepadTracker { if (it == 11) ds4Pad else null }
        ds4Tracker.onDeviceAdded(11)
        val ev2 = joystickMotion(deviceId = 11, axes = mapOf(MotionEvent.AXIS_RX to 1f, MotionEvent.AXIS_RY to 1f))
        val res2 = ds4Tracker.onGenericMotionEvent(ev2)
        ev2.recycle()
        assertEquals(0, res2.snapshot.rx)
        assertEquals(0, res2.snapshot.ry)
    }

    @Test
    fun mapsAnalogTriggersBrakeGasNegativeRangeAndDigitalFallback() {
        // Standard 0..1 triggers + BRAKE/GAS aliases.
        val pad = fakeGamepad(id = 7)
        val tracker = PhysicalGamepadTracker { if (it == 7) pad else null }
        tracker.onDeviceAdded(7)

        // Digital L2/R2 work before any analog trigger motion has been seen.
        val l2Down = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_L2))
        assertTrue(l2Down.consumed)
        assertEquals(255, l2Down.snapshot.lt)
        tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_BUTTON_L2))

        // Partial analog pull on LTRIGGER and GAS.
        val analog = joystickMotion(axes = mapOf(MotionEvent.AXIS_LTRIGGER to 0.51f, MotionEvent.AXIS_GAS to 1f))
        val analogRes = tracker.onGenericMotionEvent(analog)
        analog.recycle()
        assertTrue("lt=${analogRes.snapshot.lt} should be near half", analogRes.snapshot.lt in 120..135)
        assertEquals(255, analogRes.snapshot.rt)

        // Once analog LT is seen, digital KEYCODE_BUTTON_L2 does not clobber partial pull to 255.
        val l2WhilePartial = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_L2))
        assertTrue(l2WhilePartial.consumed)
        assertTrue("lt=${l2WhilePartial.snapshot.lt} stays analog", l2WhilePartial.snapshot.lt in 120..135)

        // BRAKE alias drives LT as well.
        val brake = joystickMotion(axes = mapOf(MotionEvent.AXIS_BRAKE to 1f, MotionEvent.AXIS_RTRIGGER to 0.01f))
        val brakeRes = tracker.onGenericMotionEvent(brake)
        brake.recycle()
        assertEquals(255, brakeRes.snapshot.lt)
        assertEquals(0, brakeRes.snapshot.rt) // 0.01 is below TRIGGER_DEAD_ZONE

        // Quirky -1..1 trigger MotionRange normalizes cleanly (-1 -> 0, 0 -> ~128, +1 -> 255).
        val negRangePad = fakeGamepad(id = 12, triggerMin = -1f)
        val negTracker = PhysicalGamepadTracker { if (it == 12) negRangePad else null }
        negTracker.onDeviceAdded(12)
        val rest = joystickMotion(deviceId = 12, axes = mapOf(MotionEvent.AXIS_LTRIGGER to -1f, MotionEvent.AXIS_RTRIGGER to 0f))
        val restRes = negTracker.onGenericMotionEvent(rest)
        rest.recycle()
        assertEquals(0, restRes.snapshot.lt)
        assertTrue("rt=${restRes.snapshot.rt} should be ~half", restRes.snapshot.rt in 120..135)
    }

    @Test
    fun dpadKeysAndHatAxesDoNotClobberEachOther() {
        val pad = fakeGamepad(id = 7)
        val tracker = PhysicalGamepadTracker { if (it == 7) pad else null }
        tracker.onDeviceAdded(7)

        // Hold digital DPAD_UP key.
        val upDown = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DPAD_UP, source = InputDevice.SOURCE_DPAD))
        assertTrue(upDown.consumed)
        assertEquals(PadSnapshot.UP, upDown.snapshot.buttons)

        // Moving left stick sends AXIS_HAT_X=0, AXIS_HAT_Y=0: digital DPAD_UP must remain held.
        val stickMove = joystickMotion(axes = mapOf(MotionEvent.AXIS_X to 1f))
        val stickRes = tracker.onGenericMotionEvent(stickMove)
        stickMove.recycle()
        assertEquals(PadSnapshot.UP, stickRes.snapshot.buttons)
        assertEquals(32767, stickRes.snapshot.lx)

        // Hat diagonal right + down combines cleanly, then releases independently of key DPAD_UP.
        val hatDiag = joystickMotion(axes = mapOf(MotionEvent.AXIS_HAT_X to 1f, MotionEvent.AXIS_HAT_Y to 1f))
        val hatRes = tracker.onGenericMotionEvent(hatDiag)
        hatDiag.recycle()
        assertEquals(PadSnapshot.UP or PadSnapshot.RIGHT or PadSnapshot.DOWN, hatRes.snapshot.buttons)

        val hatNeutral = joystickMotion(axes = mapOf(MotionEvent.AXIS_HAT_X to 0f, MotionEvent.AXIS_HAT_Y to 0f))
        val neutralRes = tracker.onGenericMotionEvent(hatNeutral)
        hatNeutral.recycle()
        assertEquals(PadSnapshot.UP, neutralRes.snapshot.buttons)
    }

    @Test
    fun disconnectImmediatelyReleasesHeldInputsAndMultipleControllersSwitchCleanly() {
        val pad1 = fakeGamepad(id = 7, name = "Controller 1")
        val pad2 = fakeGamepad(id = 8, name = "Controller 2")
        val byId = mapOf(7 to pad1, 8 to pad2)
        val tracker = PhysicalGamepadTracker { byId[it] }
        tracker.syncDevices(listOf(7, 8))
        assertEquals(7, tracker.activeDeviceId)

        // Controller 1 presses A; Controller 2 pressing B while 1 is held is consumed without stomping 1.
        tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_A, deviceId = 7))
        val secondWhileHeld = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_B, deviceId = 8))
        assertTrue(secondWhileHeld.consumed)
        assertFalse(secondWhileHeld.changed)
        assertEquals(7, tracker.activeDeviceId)
        assertEquals(PadSnapshot.A, tracker.snapshot.buttons)

        // Disconnecting active Controller 1 releases A immediately and moves ownership to Controller 2.
        val afterRemove = tracker.onDeviceRemoved(7)
        assertNotNull(afterRemove)
        assertEquals(PadSnapshot(), afterRemove)
        assertEquals(8, tracker.activeDeviceId)

        // Removing an inactive device returns null.
        assertNull(tracker.onDeviceRemoved(99))

        // Re-adding Controller 1: while Controller 2 is neutral, pressing X on Controller 1 switches active to 1.
        tracker.onDeviceAdded(7)
        val switchBack = tracker.onKeyEvent(keyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_X, deviceId = 7))
        assertTrue(switchBack.consumed)
        assertTrue(switchBack.changed)
        assertEquals(7, tracker.activeDeviceId)
        assertEquals(PadSnapshot.X, switchBack.snapshot.buttons)
    }

    @Test
    fun ignoresTouchAndMouseMotionEvents() {
        val pad = fakeGamepad(id = 7)
        val tracker = PhysicalGamepadTracker { if (it == 7) pad else null }
        val touch = joystickMotion(deviceId = 7, source = InputDevice.SOURCE_TOUCHSCREEN, axes = mapOf(MotionEvent.AXIS_X to 1f))
        val res = tracker.onGenericMotionEvent(touch)
        touch.recycle()
        assertFalse(res.consumed)
        assertEquals(PadSnapshot(), res.snapshot)
    }

    @Test
    fun autoHideRespectsOptionAndManualRevealGraceWindow() {
        assertFalse(
            PhysicalGamepadMapper.shouldAutoHide(
                autoHideEnabled = false,
                currentlyHidden = false,
                choosing = false,
                activePhysicalInput = true,
                nowMs = 10_000L,
                revealedManuallyAtMs = 0L,
            ),
        )
        assertTrue(
            PhysicalGamepadMapper.shouldAutoHide(
                autoHideEnabled = true,
                currentlyHidden = false,
                choosing = false,
                activePhysicalInput = true,
                nowMs = 10_000L,
                revealedManuallyAtMs = 0L,
            ),
        )
        // Inside the 3-second grace window after manually tapping the reveal handle: stay visible.
        assertFalse(
            PhysicalGamepadMapper.shouldAutoHide(
                autoHideEnabled = true,
                currentlyHidden = false,
                choosing = false,
                activePhysicalInput = true,
                nowMs = 12_999L,
                revealedManuallyAtMs = 10_000L,
            ),
        )
        // Past the grace window: auto-hide again.
        assertTrue(
            PhysicalGamepadMapper.shouldAutoHide(
                autoHideEnabled = true,
                currentlyHidden = false,
                choosing = false,
                activePhysicalInput = true,
                nowMs = 13_000L,
                revealedManuallyAtMs = 10_000L,
            ),
        )
        // Someone is in the options, with a thumb on a stick: they stay.
        assertFalse(
            PhysicalGamepadMapper.shouldAutoHide(
                autoHideEnabled = true,
                currentlyHidden = false,
                choosing = true,
                activePhysicalInput = true,
                nowMs = 13_000L,
                revealedManuallyAtMs = 0L,
            ),
        )
    }

    private fun store(values: HashMap<String, Any>) = object : GamepadPrefs.Store {
        override fun getBoolean(key: String, default: Boolean): Boolean = values[key] as? Boolean ?: default
        override fun putBoolean(key: String, value: Boolean) {
            values[key] = value
        }

        override fun getInt(key: String, default: Int): Int = values[key] as? Int ?: default
        override fun putInt(key: String, value: Int) {
            values[key] = value
        }

        override fun getString(key: String, default: String): String = values[key] as? String ?: default
        override fun putString(key: String, value: String) {
            values[key] = value
        }
    }

    @Test
    fun gamepadOptionsAreKeptAndAnUnknownSizeIsTheUsualOne() {
        val values = HashMap<String, Any>()
        val store = store(values)
        assertEquals(GamepadOptions(size = 100, vibration = true, partway = false, introSeen = false), GamepadPrefs.loadOptions(store))
        val mine = GamepadOptions(
            size = 110, vibration = false, partway = true, rumble = false, visibility = 82, introSeen = true,
            arrangement = PadArrangement.USUAL.with(PadPart.LT, PadTweak(PadPlace(PadEdge.LEFT, 80.5f, 300f), size = 120)),
            arrangementOverPicture = PadArrangement.USUAL.with(PadPart.GUIDE, PadTweak(hidden = true)),
        )
        GamepadPrefs.saveOptions(store, mine)
        assertEquals(mine, GamepadPrefs.loadOptions(store))
        // From before there was rumble: it follows the vibration somebody turned off.
        values.remove(GamepadPrefs.RUMBLE)
        assertEquals(false, GamepadPrefs.loadOptions(store).rumble)
        assertEquals(listOf(90, 100, 110), GamepadOptions.SIZES)
        values[GamepadPrefs.SIZE] = 300
        assertEquals(100, GamepadPrefs.loadOptions(store).size)
        values[GamepadPrefs.ARRANGEMENT] = "{"
        assertEquals("one that can't be read is the usual pad", PadArrangement.USUAL, GamepadPrefs.loadOptions(store).arrangement)
        values[GamepadPrefs.VISIBILITY] = 5
        assertEquals("medium", 66, GamepadPrefs.loadOptions(store).visibility)
    }

    @Test
    fun gamepadPrefsRoundTripAutoHideOption() {
        val store = store(HashMap())
        assertFalse(GamepadPrefs.loadAutoHide(store))
        GamepadPrefs.saveAutoHide(store, true)
        assertTrue(GamepadPrefs.loadAutoHide(store))
        GamepadPrefs.saveAutoHide(store, false)
        assertFalse(GamepadPrefs.loadAutoHide(store))
    }
}
