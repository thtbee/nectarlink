// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.File
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.TimeUnit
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
 * What each device is comes from sysfs where the helper may read it, and
 * otherwise from `getevent -i`, which asks the devices themselves: a user
 * build's SELinux keeps the shell out of sysfs's capabilities files, not out
 * of the devices.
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
    const val BUS_BLUETOOTH = 0x05
    const val BUS_VIRTUAL = 0x06

    private const val GETEVENT_MS = 2_000L
    private const val GETEVENT_CHARS = 256 * 1024
    /** Where the helper's own uhid devices say they are ([UhidBridge]'s `phys`). */
    private const val OWN_UHID = "nectarlink/uhid"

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

    /**
     * The phone's own touchscreens and keys, from sysfs under [root], or where
     * no device's capabilities there can be read, from [listed] (`getevent -i`).
     */
    fun devices(
        root: File = File(SYS_INPUT),
        arch: String? = System.getProperty("os.arch"),
        abis64: Boolean = android.os.Build.SUPPORTED_64_BIT_ABIS.isNotEmpty(),
        listed: () -> String? = ::listInputDevices,
    ): List<Device> {
        val entries = root.listFiles { file -> file.name.startsWith("event") }?.sortedBy { it.name }.orEmpty()
        fun read(dir: File, name: String) = runCatching { File(dir, name).readText().trim() }.getOrNull()
        val found = entries.map { entry ->
            val device = File(entry, "device")
            val caps = File(device, "capabilities")
            val maps = listOf(read(caps, "ev"), read(caps, "key"), read(caps, "abs"), read(device, "properties"))
            Triple(entry, device, maps)
        }
        if (found.none { it.third[0] != null }) {
            return parseListed(listed().orEmpty()).filter { device ->
                // Made in software, where sysfs still says where a device is.
                val entry = File(root, device.node.substringAfterLast('/'))
                "/devices/virtual/" !in runCatching { entry.canonicalPath }.getOrDefault(entry.path)
            }
        }
        val bits = wordBits(found.flatMap { it.third }, arch, abis64)
        return found.mapNotNull { (entry, device, maps) ->
            val path = runCatching { entry.canonicalPath }.getOrDefault(entry.path)
            val kind = classify(path, maps[0], maps[1], maps[2], maps[3], bits) ?: return@mapNotNull null
            Device("/dev/input/${entry.name}", read(device, "name").orEmpty(), kind)
        }
    }

    /**
     * What a device `getevent -i` listed is, from its [bus], where it says it
     * is ([location]), its [keys] and [abs] axes, and whether it's a direct
     * input device ([direct]; null when its properties couldn't be read): null
     * for one that can't pick the phone up, or that isn't the phone's own (a
     * Bluetooth or virtual device, the helper's own uhid devices). A device
     * whose bus isn't known isn't counted.
     */
    fun classifyListed(bus: Int?, location: String, keys: Set<Int>, abs: Set<Int>, direct: Boolean?): Kind? {
        if (bus == null || bus == BUS_BLUETOOTH || bus == BUS_VIRTUAL || OWN_UHID in location) return null
        if (ABS_MT_POSITION_X in abs && ABS_MT_POSITION_Y in abs && direct != false) return Kind.TOUCHSCREEN
        if (KEYS.any { it in keys }) return Kind.KEYS
        return null
    }

    /**
     * The phone's own touchscreens and keys in [text], what `getevent -i`
     * prints: per device its node, bus, name and location, its events (codes
     * in hex, an axis per line with its range), and its input properties.
     * Lines it doesn't know (an error about a device) are skipped.
     */
    fun parseListed(text: String): List<Device> {
        // Here, not in the object: none of it may be in the Play build (InputServer.pickupDevicesFor).
        val listedDevice = Regex("add device \\d+: (/dev/input/event\\d+)")
        val listedType = Regex("[A-Z]+\\s*\\(([0-9a-fA-F]{4})\\):(.*)")
        val listedCodes = Regex("[0-9a-fA-F]{4}(\\s+[0-9a-fA-F]{4})*")
        val listedAxis = Regex("([0-9a-fA-F]{4})\\s*:.*")
        val listedProp = Regex("INPUT_PROP_[A-Z0-9_]+")
        val devices = ArrayList<Device>()
        var node: String? = null
        var bus: Int? = null
        var name = ""
        var location = ""
        val keys = HashSet<Int>()
        val abs = HashSet<Int>()
        var direct: Boolean? = null
        var inEvents = false
        var inProps = false
        var type = -1
        fun finish() {
            val at = node ?: return
            classifyListed(bus, location, keys, abs, direct)?.let { devices += Device(at, name, it) }
        }
        fun quoted(value: String) = value.trim().removeSurrounding("\"")
        fun add(code: Int) {
            when (type) {
                EV_KEY -> keys += code
                EV_ABS -> abs += code
            }
        }
        fun codes(rest: String) {
            val axis = listedAxis.matchEntire(rest)
            when {
                axis != null -> add(axis.groupValues[1].toInt(16))
                listedCodes.matches(rest) -> rest.split(Regex("\\s+")).forEach { add(it.toInt(16)) }
                else -> type = -1
            }
        }
        for (raw in text.lineSequence()) {
            val line = raw.trim()
            if (line.startsWith("add device")) {
                finish()
                node = listedDevice.matchEntire(line)?.groupValues?.get(1)
                bus = null
                name = ""
                location = ""
                keys.clear()
                abs.clear()
                direct = null
                inEvents = false
                inProps = false
                type = -1
                continue
            }
            if (node == null || line.isEmpty()) continue
            val labelled = if (inEvents) listedType.matchEntire(line) else null
            when {
                line.startsWith("bus:") -> bus = line.removePrefix("bus:").trim().toIntOrNull(16)
                line.startsWith("name:") -> name = quoted(line.removePrefix("name:"))
                line.startsWith("location:") -> location = quoted(line.removePrefix("location:"))
                line == "events:" -> {
                    inEvents = true
                    inProps = false
                }
                line == "input props:" -> {
                    inEvents = false
                    inProps = true
                }
                labelled != null -> {
                    type = labelled.groupValues[1].toInt(16)
                    codes(labelled.groupValues[2].trim())
                }
                inEvents && type >= 0 -> codes(line)
                inProps && line == "<none>" -> direct = false
                inProps && listedProp.matches(line) -> direct = direct == true || line == "INPUT_PROP_DIRECT"
            }
        }
        finish()
        return devices
    }

    /**
     * What `getevent -i` prints, read for at most [GETEVENT_MS] (it lists the
     * devices and ends); null when it can't be run.
     */
    private fun listInputDevices(): String? = runCatching {
        val proc = ProcessBuilder("/system/bin/getevent", "-i").redirectErrorStream(true).start()
        val text = StringBuilder()
        val reader = thread(isDaemon = true, name = "input-list") {
            runCatching {
                proc.inputStream.bufferedReader().use { r ->
                    // All of it is read, so it never waits on a full pipe; the start is kept.
                    val buf = CharArray(4096)
                    while (true) {
                        val n = r.read(buf)
                        if (n < 0) break
                        synchronized(text) {
                            if (text.length < GETEVENT_CHARS) text.append(buf, 0, minOf(n, GETEVENT_CHARS - text.length))
                        }
                    }
                }
            }
        }
        if (!proc.waitFor(GETEVENT_MS, TimeUnit.MILLISECONDS)) proc.destroy()
        reader.join(500)
        synchronized(text) { text.toString() }
    }.getOrNull()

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
