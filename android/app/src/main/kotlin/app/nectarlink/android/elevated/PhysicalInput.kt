// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import java.io.File
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/**
 * Someone picking up the phone while its own screen is dark for a PC (#1424):
 * a finger on its touchscreen, or its volume keys. The helper then lights the
 * screen, so nobody is left with a dark phone they can't use. The power key
 * is left to Android: it puts the phone to sleep, and the screen lights as
 * usual when it wakes.
 *
 * Read straight from the kernel's input devices (`/dev/input/event*`), as
 * `getevent` does: the shell user is in the `input` group, and so is a helper
 * started through Shizuku, wireless debugging or root. Input the PC sends is
 * injected into Android above the kernel and never shows up there, so only
 * the phone's own hardware counts. The helper's own gamepads, and Bluetooth
 * keyboards, are kernel devices made in software (`uhid`, under
 * `/devices/virtual`), and are left out too.
 *
 * Read only: the devices are never grabbed, so Android gets every event as
 * usual and at once. Each device is read on its own thread, blocked in the
 * kernel until something happens, and only while the screen is held dark
 * ([Watch]).
 */
internal object PhysicalInput {
    /** Where the kernel lists its input devices. */
    const val SYS_INPUT = "/sys/class/input"

    const val EV_KEY = 0x01
    const val EV_ABS = 0x03
    const val KEY_VOLUMEDOWN = 114
    const val KEY_VOLUMEUP = 115
    const val KEY_POWER = 116
    const val KEY_WAKEUP = 143
    const val BTN_TOUCH = 0x14a
    const val ABS_MT_POSITION_X = 0x35
    const val ABS_MT_POSITION_Y = 0x36
    const val ABS_MT_TRACKING_ID = 0x39
    /** A touchscreen, not a touchpad: what's touched is what's shown. */
    const val INPUT_PROP_DIRECT = 1

    /** The phone's own keys that pick it up. */
    private val KEYS = setOf(KEY_VOLUMEUP, KEY_VOLUMEDOWN)

    /** A touchscreen's own keys that do: a finger down, and a double tap that wakes the phone. */
    private val TOUCH_KEYS = setOf(BTN_TOUCH, KEY_WAKEUP)

    enum class Kind {
        /** The phone's touchscreen. */
        TOUCHSCREEN,

        /** Its volume keys. */
        KEYS,
    }

    /** An input device of the phone's own: its node (`/dev/input/event3`) and what it is. */
    data class Device(val node: String, val name: String, val kind: Kind)

    /** What picked the phone up. */
    enum class Pickup {
        TOUCH,

        /** A volume key. */
        KEY,
    }

    /** One `struct input_event`, without its time. */
    data class Event(val type: Int, val code: Int, val value: Int)

    /**
     * Whether bit [bit] is set in a kernel bitmap as sysfs shows it: hex
     * words of [wordBits] each, the highest first.
     */
    fun hasBit(bitmap: String?, bit: Int, wordBits: Int): Boolean {
        val words = bitmap?.trim()?.split(Regex("\\s+"))?.filter { it.isNotEmpty() } ?: return false
        val index = words.size - 1 - bit / wordBits
        if (index !in words.indices) return false
        val word = runCatching { java.lang.Long.parseUnsignedLong(words[index], 16) }.getOrNull() ?: return false
        return (word ushr (bit % wordBits)) and 1L == 1L
    }

    /**
     * What a device is, from its capabilities as sysfs shows them ([ev],
     * [key], [abs] and [props] bitmaps) and where it is in sysfs ([path]):
     * null for one that can't pick the phone up, or that's made in software.
     */
    fun classify(path: String, ev: String?, key: String?, abs: String?, props: String?, wordBits: Int): Kind? {
        if ("/devices/virtual/" in path) return null
        val touch = hasBit(ev, EV_ABS, wordBits) &&
            hasBit(abs, ABS_MT_POSITION_X, wordBits) && hasBit(abs, ABS_MT_POSITION_Y, wordBits) &&
            // Older kernels don't say; a phone's multi-touch panel is its touchscreen.
            (props == null || hasBit(props, INPUT_PROP_DIRECT, wordBits))
        if (touch) return Kind.TOUCHSCREEN
        if (hasBit(ev, EV_KEY, wordBits) && KEYS.any { hasBit(key, it, wordBits) }) return Kind.KEYS
        return null
    }

    /**
     * The bits in a word of the kernel's bitmaps: 64 on a 64-bit kernel. A
     * word longer than 32 bits says so by itself; otherwise the kernel's
     * machine ([arch], which a 32-bit process on a 64-bit kernel sees as
     * `armv8l`) or a 64-bit ABI the phone runs ([abis64]) does.
     */
    fun wordBits(bitmaps: List<String?>, arch: String?, abis64: Boolean): Int {
        val longWord = bitmaps.any { map -> map?.trim()?.split(Regex("\\s+"))?.any { it.length > 8 } == true }
        val arch64 = arch != null && ("64" in arch || arch == "armv8l")
        return if (longWord || arch64 || abis64) 64 else 32
    }

    /** The phone's own touchscreens and keys, from sysfs under [root]. */
    fun devices(
        root: File = File(SYS_INPUT),
        arch: String? = System.getProperty("os.arch"),
        abis64: Boolean = android.os.Build.SUPPORTED_64_BIT_ABIS.isNotEmpty(),
    ): List<Device> {
        val entries = root.listFiles { file -> file.name.startsWith("event") }?.sortedBy { it.name }.orEmpty()
        fun read(dir: File, name: String) = runCatching { File(dir, name).readText().trim() }.getOrNull()
        val found = entries.map { entry ->
            val device = File(entry, "device")
            val caps = File(device, "capabilities")
            val maps = listOf(read(caps, "ev"), read(caps, "key"), read(caps, "abs"), read(device, "properties"))
            Triple(entry, device, maps)
        }
        val bits = wordBits(found.flatMap { it.third }, arch, abis64)
        return found.mapNotNull { (entry, device, maps) ->
            val path = runCatching { entry.canonicalPath }.getOrDefault(entry.path)
            val kind = classify(path, maps[0], maps[1], maps[2], maps[3], bits) ?: return@mapNotNull null
            Device("/dev/input/${entry.name}", read(device, "name").orEmpty(), kind)
        }
    }

    /**
     * The size of one `struct input_event` as the kernel hands it to this
     * process: its time is two longs, so 24 bytes for a [process64] process
     * and 16 for a 32-bit one.
     */
    fun eventSize(process64: Boolean): Int = if (process64) 24 else 16

    /** The events in the first [length] bytes of [buffer], records of [size] bytes. */
    fun events(buffer: ByteArray, length: Int, size: Int): List<Event> {
        val data = ByteBuffer.wrap(buffer, 0, length).order(ByteOrder.LITTLE_ENDIAN)
        return (0 until length / size).map { i ->
            val at = i * size + size - 8
            Event(data.getShort(at).toInt() and 0xffff, data.getShort(at + 2).toInt() and 0xffff, data.getInt(at + 4))
        }
    }

    /**
     * Whether [event] from a device of [kind] picks the phone up: a finger
     * coming down on its touchscreen, a double tap that wakes it, or a volume
     * key pressed. A touchscreen's other keys are its own states (a palm, the
     * phone in a pocket, a grip, a finger on its fingerprint reader) and don't
     * count; nor do releases, fingers moving, or the power key.
     */
    fun pickup(kind: Kind, event: Event): Pickup? = when (kind) {
        Kind.TOUCHSCREEN -> when {
            event.type == EV_KEY && event.value == 1 && event.code in TOUCH_KEYS -> Pickup.TOUCH
            event.type == EV_ABS && event.code == ABS_MT_TRACKING_ID && event.value >= 0 -> Pickup.TOUCH
            else -> null
        }
        Kind.KEYS -> if (event.type == EV_KEY && event.value == 1 && event.code in KEYS) Pickup.KEY else null
    }

    /**
     * Reads [devices] until the phone is picked up or [stop] is called, and
     * tells [onPickup], on a reader's thread, until it takes one (true).
     * Closing a device wakes the thread blocked reading it, so nothing is
     * left behind.
     */
    class Watch(
        private val devices: List<Device>,
        private val eventSize: Int,
        private val onPickup: (Pickup) -> Boolean,
    ) {
        private val streams = ArrayList<FileInputStream>()
        private val done = AtomicBoolean(false)

        /** Opens and reads each device it can; how many that was. */
        @Synchronized
        fun start(): Int {
            for (device in devices) {
                val stream = runCatching { FileInputStream(device.node) }.getOrNull() ?: continue
                streams += stream
                thread(isDaemon = true, name = "pickup-${device.node.substringAfterLast('/')}") { read(device, stream) }
            }
            return streams.size
        }

        private fun read(device: Device, stream: FileInputStream) {
            val buffer = ByteArray(eventSize * 64)
            try {
                while (!done.get()) {
                    val length = stream.read(buffer)
                    if (length <= 0) break
                    val picked = events(buffer, length, eventSize).firstNotNullOfOrNull { pickup(device.kind, it) } ?: continue
                    if (!done.get() && onPickup(picked)) {
                        done.set(true)
                        break
                    }
                }
            } catch (_: java.io.IOException) {
                // Closed by stop(), or the device went.
            } finally {
                runCatching { stream.close() }
            }
        }

        /** Stops reading; each thread ends as its device closes. */
        @Synchronized
        fun stop() {
            done.set(true)
            streams.forEach { runCatching { it.close() } }
            streams.clear()
        }
    }
}
