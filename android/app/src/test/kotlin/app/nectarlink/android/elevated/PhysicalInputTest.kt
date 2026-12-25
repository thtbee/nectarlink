// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.PhysicalInput.Event
import app.nectarlink.android.elevated.PhysicalInput.Kind
import app.nectarlink.android.elevated.PhysicalInput.Pickup
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PhysicalInputTest {
    // A touchscreen's abs bitmap on a 64-bit kernel: ABS_X/Y, and ABS_MT_SLOT, the
    // touch's size, its position (0x35, 0x36) and its tracking id.
    private val touchAbs = "667800000000003"
    // gpio-keys with volume down and up and power (114, 115, 116), on a 64-bit kernel.
    private val volumeKeys = "1c000000000000 0"

    @Test
    fun bitsAreReadFromTheLowestWordUp() {
        assertTrue(PhysicalInput.hasBit("1c000000000000 0", PhysicalInput.KEY_POWER, 64))
        assertTrue(PhysicalInput.hasBit("1c000000000000 0", PhysicalInput.KEY_VOLUMEUP, 64))
        assertFalse(PhysicalInput.hasBit("1c000000000000 0", 1, 64))
        // The same keys on a 32-bit kernel: 116 is bit 20 of the fourth word from the end.
        assertTrue(PhysicalInput.hasBit("1c0000 0 0 0", PhysicalInput.KEY_POWER, 32))
        assertTrue(PhysicalInput.hasBit("b", 0, 64))
        assertFalse(PhysicalInput.hasBit("b", 2, 64))
        assertFalse(PhysicalInput.hasBit("", 0, 64))
        assertFalse(PhysicalInput.hasBit(null, 0, 64))
        assertFalse(PhysicalInput.hasBit("zz", 0, 64))
        assertFalse("past the bitmap", PhysicalInput.hasBit("1", 200, 64))
    }

    @Test
    fun theTouchscreenAndThePowerAndVolumeKeysAreThePhonesOwn() {
        val panel = "/sys/devices/platform/soc/a94000.i2c/i2c-2/2-0038/input/input3/event3"
        assertEquals(Kind.TOUCHSCREEN, PhysicalInput.classify(panel, "b", "400 0 0 0 0 0", touchAbs, "2", 64))
        // An older kernel without properties.
        assertEquals(Kind.TOUCHSCREEN, PhysicalInput.classify(panel, "b", null, touchAbs, null, 64))
        val keys = "/sys/devices/platform/soc/soc:gpio_keys/input/input1/event1"
        assertEquals(Kind.KEYS, PhysicalInput.classify(keys, "3", volumeKeys, null, "0", 64))
        // A touchpad (not direct) isn't the screen; a device with no such keys picks nothing up.
        assertNull(PhysicalInput.classify(panel, "b", null, touchAbs, "1", 64))
        assertNull(PhysicalInput.classify(keys, "3", "8000 0", null, "0", 64))
        // The power key alone is left to Android.
        assertNull(PhysicalInput.classify("/sys/devices/platform/soc/qpnp-power-on/input/input0/event0", "3", "10000000000000 0", null, "0", 64))
        // A hall sensor: switches only.
        assertNull(PhysicalInput.classify(keys, "21", null, null, "0", 64))
    }

    @Test
    fun devicesMadeInSoftwareNeverCount() {
        // The helper's own gamepads and Bluetooth keyboards are uhid devices; a
        // fingerprint reader's uinput device too.
        val uhid = "/sys/devices/virtual/misc/uhid/0005:046D:B342.0001/input/input9/event9"
        assertNull(PhysicalInput.classify(uhid, "3", volumeKeys, null, "0", 64))
        assertNull(PhysicalInput.classify("/sys/devices/virtual/input/input7/event7", "b", null, touchAbs, "2", 64))
    }

    @Test
    fun theKernelsWordSizeIsWorkedOut() {
        assertEquals(64, PhysicalInput.wordBits(listOf("1c000000000000 0"), "armv7l", abis64 = false))
        assertEquals(64, PhysicalInput.wordBits(listOf("3"), "aarch64", abis64 = false))
        assertEquals(64, PhysicalInput.wordBits(listOf("3"), "armv8l", abis64 = false))
        assertEquals(64, PhysicalInput.wordBits(listOf("3"), null, abis64 = true))
        assertEquals(32, PhysicalInput.wordBits(listOf("3", null, "1c0000 0 0 0"), "armv7l", abis64 = false))
    }

    @Test
    fun eventRecordsAreReadForEitherProcessSize() {
        for (process64 in listOf(true, false)) {
            val size = PhysicalInput.eventSize(process64)
            val events = listOf(
                Event(PhysicalInput.EV_ABS, PhysicalInput.ABS_MT_TRACKING_ID, 41),
                Event(PhysicalInput.EV_KEY, PhysicalInput.BTN_TOUCH, 1),
                Event(PhysicalInput.EV_ABS, PhysicalInput.ABS_MT_TRACKING_ID, -1),
            )
            val buffer = ByteBuffer.allocate(size * events.size + 5).order(ByteOrder.LITTLE_ENDIAN)
            for (event in events) {
                // The time: two longs of the process's size.
                buffer.put(ByteArray(size - 8) { 0x7f.toByte() })
                buffer.putShort(event.type.toShort()).putShort(event.code.toShort()).putInt(event.value)
            }
            // A partial record at the end is left alone.
            assertEquals(events, PhysicalInput.events(buffer.array(), size * events.size + 5, size))
        }
        assertEquals(24, PhysicalInput.eventSize(true))
        assertEquals(16, PhysicalInput.eventSize(false))
    }

    @Test
    fun aFingerDownOrAKeyPressPicksThePhoneUp() {
        val down = Event(PhysicalInput.EV_ABS, PhysicalInput.ABS_MT_TRACKING_ID, 12)
        assertEquals(Pickup.TOUCH, PhysicalInput.pickup(Kind.TOUCHSCREEN, down))
        assertEquals(Pickup.TOUCH, PhysicalInput.pickup(Kind.TOUCHSCREEN, Event(PhysicalInput.EV_KEY, PhysicalInput.BTN_TOUCH, 1)))
        // A double tap that wakes the phone comes as a key from its touchscreen.
        assertEquals(Pickup.TOUCH, PhysicalInput.pickup(Kind.TOUCHSCREEN, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_WAKEUP, 1)))
        assertEquals(Pickup.KEY, PhysicalInput.pickup(Kind.KEYS, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_VOLUMEDOWN, 1)))
        assertEquals(Pickup.KEY, PhysicalInput.pickup(Kind.KEYS, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_VOLUMEUP, 1)))

        // The power key is Android's: it sleeps the phone, which lights as usual when it wakes.
        assertNull(PhysicalInput.pickup(Kind.KEYS, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_POWER, 1)))
        assertNull(PhysicalInput.pickup(Kind.TOUCHSCREEN, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_POWER, 1)))
        // A touchscreen's own states (a palm, a pocket, a grip, a fingerprint) are keys of its own.
        for (code in listOf(0x2f6, 0x2fe, 0x152, 0x14d, 0x1d0, 0x3b)) {
            assertNull("$code", PhysicalInput.pickup(Kind.TOUCHSCREEN, Event(PhysicalInput.EV_KEY, code, 1)))
        }
        // A volume key is a key, not a touch, and a keys device's wake key doesn't count.
        assertNull(PhysicalInput.pickup(Kind.KEYS, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_WAKEUP, 1)))

        // Lifting a finger, moving it, releasing or holding a key, other keys: nothing.
        assertNull(PhysicalInput.pickup(Kind.TOUCHSCREEN, Event(PhysicalInput.EV_ABS, PhysicalInput.ABS_MT_TRACKING_ID, -1)))
        assertNull(PhysicalInput.pickup(Kind.TOUCHSCREEN, Event(PhysicalInput.EV_ABS, PhysicalInput.ABS_MT_POSITION_X, 300)))
        assertNull(PhysicalInput.pickup(Kind.TOUCHSCREEN, Event(PhysicalInput.EV_KEY, PhysicalInput.BTN_TOUCH, 0)))
        assertNull(PhysicalInput.pickup(Kind.KEYS, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_VOLUMEUP, 0)))
        assertNull(PhysicalInput.pickup(Kind.KEYS, Event(PhysicalInput.EV_KEY, PhysicalInput.KEY_VOLUMEUP, 2)))
        assertNull(PhysicalInput.pickup(Kind.KEYS, Event(PhysicalInput.EV_KEY, 0x2fe, 1)))
        assertNull(PhysicalInput.pickup(Kind.KEYS, Event(0, 0, 0)))
        // Keys don't move fingers.
        assertNull(PhysicalInput.pickup(Kind.KEYS, down))
    }

    @Test
    fun devicesAreFoundInSysfs() {
        val root = Files.createTempDirectory("input").toFile()
        try {
            fun device(event: String, name: String, ev: String, key: String?, abs: String?, props: String) {
                val dir = File(root, "$event/device").apply { mkdirs() }
                File(dir, "name").writeText("$name\n")
                File(dir, "properties").writeText("$props\n")
                File(dir, "capabilities").mkdirs()
                File(dir, "capabilities/ev").writeText("$ev\n")
                key?.let { File(dir, "capabilities/key").writeText("$it\n") }
                abs?.let { File(dir, "capabilities/abs").writeText("$it\n") }
            }
            device("event0", "qpnp_pon", "3", "1c000000000000 0", null, "0")
            device("event2", "fts_ts", "b", "400 0 0 0 0 0", touchAbs, "2")
            device("event4", "hall", "21", null, null, "0")
            File(root, "mice").mkdirs()
            val found = PhysicalInput.devices(root, arch = "aarch64", abis64 = true) { error("sysfs was readable") }
            assertEquals(
                listOf(
                    PhysicalInput.Device("/dev/input/event0", "qpnp_pon", Kind.KEYS),
                    PhysicalInput.Device("/dev/input/event2", "fts_ts", Kind.TOUCHSCREEN),
                ),
                found,
            )
            assertEquals(emptyList<PhysicalInput.Device>(), PhysicalInput.devices(File(root, "missing"), "aarch64", true) { null })
        } finally {
            root.deleteRecursively()
        }
    }

    // What `getevent -i` printed on a user build, where sysfs's capabilities can't be read:
    // the phone's keys, its touchscreen, and what isn't the phone's own.
    private val listed = """
        add device 1: /dev/input/event0
          bus:      0019
          vendor    0001
          product   0001
          version   0100
          name:     "gpio-keys"
          location: "gpio-keys/input0"
          id:       ""
          version:  1.0.1
          events:
            KEY (0001): 0072  0073  0074
          input props:
            <none>
        could not get driver version for /dev/input/mice, Not a typewriter
        add device 2: /dev/input/event2
          bus:      0018
          vendor    0000
          product   0000
          version   0000
          name:     "fts_ts"
          location: ""
          id:       ""
          version:  1.0.1
          events:
            KEY (0001): 0141  014a  014b
            ABS (0003): 0000  : value 0, min 0, max 1079, fuzz 0, flat 0, resolution 0
                        0001  : value 0, min 0, max 2399, fuzz 0, flat 0, resolution 0
                        002f  : value 0, min 0, max 9, fuzz 0, flat 0, resolution 0
                        0030  : value 0, min 0, max 255, fuzz 0, flat 0, resolution 0
                        0035  : value 0, min 0, max 1079, fuzz 0, flat 0, resolution 0
                        0036  : value 0, min 0, max 2399, fuzz 0, flat 0, resolution 0
                        0039  : value 0, min 0, max 65535, fuzz 0, flat 0, resolution 0
          input props:
            INPUT_PROP_DIRECT
        add device 3: /dev/input/event5
          bus:      0005
          vendor    046d
          product   b342
          version   0001
          name:     "Keyboard K380"
          location: "aa:bb:cc:dd:ee:ff"
          id:       "11:22:33:44:55:66"
          version:  1.0.1
          events:
            KEY (0001): 0001  0002  0072  0073
          input props:
            <none>
        add device 4: /dev/input/event6
          bus:      0006
          vendor    0000
          product   0000
          version   0000
          name:     "virtio_input_multi_touch_1"
          location: "virtio5/input0"
          id:       ""
          version:  1.0.1
          events:
            ABS (0003): 0035  : value 0, min 0, max 1079, fuzz 0, flat 0, resolution 0
                        0036  : value 0, min 0, max 2399, fuzz 0, flat 0, resolution 0
                        0039  : value 0, min 0, max 65535, fuzz 0, flat 0, resolution 0
          input props:
            INPUT_PROP_DIRECT
        add device 5: /dev/input/event7
          bus:      0003
          vendor    18d1
          product   0002
          version   0001
          name:     "NectarLink keyboard"
          location: "nectarlink/uhid"
          id:       "nectarlink-2"
          version:  1.0.1
          events:
            KEY (0001): 0072  0073
          input props:
            <none>
        add device 6: /dev/input/event8
          bus:      0018
          vendor    0000
          product   0000
          version   0000
          name:     "touchpad"
          location: ""
          id:       ""
          version:  1.0.1
          events:
            ABS (0003): 0035  : value 0, min 0, max 1079, fuzz 0, flat 0, resolution 0
                        0036  : value 0, min 0, max 2399, fuzz 0, flat 0, resolution 0
          input props:
            INPUT_PROP_POINTER
        add device 7: /dev/input/event9
          bus:      0000
          vendor    0000
          product   0000
          version   0000
          name:     "hall"
          location: ""
          id:       ""
          version:  1.0.1
          events:
            SW  (0005): 0000
          input props:
            <none>
    """.trimIndent()

    @Test
    fun thePhonesOwnKeysAndTouchscreenAreFoundInGeteventsList() {
        assertEquals(
            listOf(
                PhysicalInput.Device("/dev/input/event0", "gpio-keys", Kind.KEYS),
                PhysicalInput.Device("/dev/input/event2", "fts_ts", Kind.TOUCHSCREEN),
            ),
            PhysicalInput.parseListed(listed),
        )
    }

    @Test
    fun geteventsListIsReadWithCare() {
        // Keys that wrap onto a second line, and properties that couldn't be read.
        val wrapped = """
            add device 1: /dev/input/event3
              bus:      0019
              name:     "keys"
              events:
                KEY (0001): 0001  0002  0003
                            0072  0073
            add device 2: /dev/input/event4
              bus:      0018
              name:     "panel"
              events:
                ABS (0003): 0035  : value 0, min 0, max 1079, fuzz 0, flat 0, resolution 0
                            0036  : value 0, min 0, max 2399, fuzz 0, flat 0, resolution 0
              input props:
        """.trimIndent()
        assertEquals(
            listOf(
                PhysicalInput.Device("/dev/input/event3", "keys", Kind.KEYS),
                PhysicalInput.Device("/dev/input/event4", "panel", Kind.TOUCHSCREEN),
            ),
            PhysicalInput.parseListed(wrapped),
        )
        // An error line in the middle of the codes ends them; its words aren't codes.
        val broken = """
            add device 1: /dev/input/event3
              bus:      0019
              events:
                KEY (0001): 0001
            could not get device input props for /dev/input/event3, face dead beef
                            0072
        """.trimIndent()
        assertEquals(emptyList<PhysicalInput.Device>(), PhysicalInput.parseListed(broken))
        // No bus, a node that isn't an input device, or nothing at all: nothing counts.
        assertEquals(emptyList<PhysicalInput.Device>(), PhysicalInput.parseListed("add device 1: /dev/input/event3\n  events:\n    KEY (0001): 0072"))
        assertEquals(emptyList<PhysicalInput.Device>(), PhysicalInput.parseListed("add device 1: /dev/uhid\n  bus: 0019\n  events:\n    KEY (0001): 0072"))
        assertEquals(emptyList<PhysicalInput.Device>(), PhysicalInput.parseListed(""))
        assertEquals(emptyList<PhysicalInput.Device>(), PhysicalInput.parseListed("getevent: not found"))
    }

    @Test
    fun onlyThePhonesOwnListedDevicesCount() {
        val touch = setOf(PhysicalInput.ABS_MT_POSITION_X, PhysicalInput.ABS_MT_POSITION_Y)
        val volume = setOf(PhysicalInput.KEY_VOLUMEUP)
        assertEquals(Kind.TOUCHSCREEN, PhysicalInput.classifyListed(0x18, "", emptySet(), touch, true))
        assertEquals(Kind.TOUCHSCREEN, PhysicalInput.classifyListed(0x18, "", emptySet(), touch, null))
        assertNull(PhysicalInput.classifyListed(0x18, "", emptySet(), touch, false))
        assertEquals(Kind.KEYS, PhysicalInput.classifyListed(0x19, "gpio-keys/input0", volume, emptySet(), false))
        assertNull(PhysicalInput.classifyListed(PhysicalInput.BUS_BLUETOOTH, "", volume, emptySet(), false))
        assertNull(PhysicalInput.classifyListed(PhysicalInput.BUS_VIRTUAL, "", emptySet(), touch, true))
        assertNull(PhysicalInput.classifyListed(0x03, "nectarlink/uhid", volume, emptySet(), false))
        assertNull(PhysicalInput.classifyListed(null, "", volume, emptySet(), false))
        // The power key alone is left to Android.
        assertNull(PhysicalInput.classifyListed(0x19, "", setOf(PhysicalInput.KEY_POWER), emptySet(), false))
    }

    @Test
    fun geteventIsAskedOnlyWhereSysfsCantBeRead() {
        val root = Files.createTempDirectory("input").toFile()
        try {
            // The devices are listed, but their capabilities can't be read.
            File(root, "event0/device").mkdirs()
            File(root, "event2/device").mkdirs()
            var asked = 0
            val found = PhysicalInput.devices(root, arch = "aarch64", abis64 = true) { asked++; listed }
            assertEquals(1, asked)
            assertEquals(listOf("/dev/input/event0", "/dev/input/event2"), found.map { it.node })
            // getevent couldn't run.
            assertEquals(emptyList<PhysicalInput.Device>(), PhysicalInput.devices(root, "aarch64", true) { null })
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun aWatchWithNothingToReadStartsNothing() {
        val watch = PhysicalInput.Watch(
            listOf(PhysicalInput.Device("/nonexistent/event9", "none", Kind.KEYS)),
            PhysicalInput.eventSize(true),
        ) { error("nothing to pick up") }
        assertEquals(0, watch.start())
        watch.stop()
    }
}
