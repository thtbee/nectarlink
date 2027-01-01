// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.os.SystemClock
import kotlin.concurrent.thread

/**
 * Kernel `/dev/uhid` bridge for registering a virtual USB HID gamepad in
 * the `shell` user context (which belongs to GID `uhid` / `input` on stock
 * Android). Falls back gracefully to
 * `InputManager.injectInputEvent` if `/dev/uhid` is restricted by SELinux.
 */
internal object UhidBridge {
    private const val UHID_DESTROY = 1
    private const val UHID_CREATE2 = 11
    private const val UHID_INPUT2 = 12
    private const val UHID_EVENT_SIZE = 4380
    private const val BUS_USB = 0x03
    private const val GAMEPAD_UNUSED_MS = 60_000L
    private const val GAMEPAD_CHECK_MS = 10_000L

    // 13-byte HID gamepad report (see GamepadMapping for the button order):
    // [buttonsLo, buttonsHi, hat (low 4 bits), lxLo, lxHi, lyLo, lyHi, rxLo, rxHi, ryLo, ryHi, lt, rt]
    private val GAMEPAD_RD = byteArrayOf(
        0x05, 0x01, // Usage Page (Generic Desktop)
        0x09, 0x05, // Usage (Game Pad)
        0xA1.toByte(), 0x01, // Collection (Application)
        0x05, 0x09, //   Usage Page (Button)
        0x19, 0x01, //   Usage Minimum (Button 1)
        0x29, 0x10, //   Usage Maximum (Button 16)
        0x15, 0x00, //   Logical Minimum (0)
        0x25, 0x01, //   Logical Maximum (1)
        0x75, 0x01, //   Report Size (1)
        0x95.toByte(), 0x10, //   Report Count (16)
        0x81.toByte(), 0x02, //   Input (Data, Variable, Absolute)
        0x05, 0x01, //   Usage Page (Generic Desktop)
        0x09, 0x39, //   Usage (Hat switch)
        0x15, 0x00, //   Logical Minimum (0)
        0x25, 0x07, //   Logical Maximum (7)
        0x35, 0x00, //   Physical Minimum (0)
        0x46, 0x3B, 0x01, // Physical Maximum (315)
        0x65, 0x14, //   Unit (degrees)
        0x75, 0x04, //   Report Size (4)
        0x95.toByte(), 0x01, //   Report Count (1)
        0x81.toByte(), 0x42, //   Input (Data, Variable, Absolute, Null state)
        0x65, 0x00, //   Unit (none)
        0x45, 0x00, //   Physical Maximum (0)
        0x75, 0x04, //   Report Size (4)
        0x95.toByte(), 0x01, //   Report Count (1)
        0x81.toByte(), 0x03, //   Input (Constant): padding
        0x09, 0x30, //   Usage (X)
        0x09, 0x31, //   Usage (Y)
        0x09, 0x32, //   Usage (Z)
        0x09, 0x35, //   Usage (Rz)
        0x16, 0x01, 0x80.toByte(), // Logical Minimum (-32767)
        0x26, 0xFF.toByte(), 0x7F, // Logical Maximum (32767)
        0x75, 0x10, //   Report Size (16)
        0x95.toByte(), 0x04, //   Report Count (4)
        0x81.toByte(), 0x02, //   Input (Data, Variable, Absolute)
        0x05, 0x02, //   Usage Page (Simulation Controls)
        0x09, 0xC5.toByte(), // Usage (Brake / LT)
        0x09, 0xC4.toByte(), // Usage (Accelerator / RT)
        0x15, 0x00, //   Logical Minimum (0)
        0x26, 0xFF.toByte(), 0x00, // Logical Maximum (255)
        0x75, 0x08, //   Report Size (8)
        0x95.toByte(), 0x02, //   Report Count (2)
        0x81.toByte(), 0x02, //   Input (Data, Variable, Absolute)
        0xC0.toByte(), // End Collection
    )

    @Volatile private var gamepadFd: java.io.RandomAccessFile? = null
    @Volatile private var gamepadAttempted = false
    /** When the last state came, and whether it had nothing held or tilted. */
    private var lastReportAt = 0L
    private var atRest = true

    private fun openDevice(name: String, product: Int, rd: ByteArray): java.io.RandomAccessFile? = runCatching {
        val raf = java.io.RandomAccessFile("/dev/uhid", "rw")
        val buf = java.nio.ByteBuffer.allocate(UHID_EVENT_SIZE).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        buf.putInt(UHID_CREATE2)
        val nameBytes = name.toByteArray(Charsets.UTF_8)
        buf.position(4)
        buf.put(nameBytes, 0, minOf(nameBytes.size, 127))
        val physBytes = "nectarlink/uhid".toByteArray(Charsets.UTF_8)
        buf.position(4 + 128)
        buf.put(physBytes, 0, minOf(physBytes.size, 63))
        val uniqBytes = "nectarlink-$product".toByteArray(Charsets.UTF_8)
        buf.position(4 + 128 + 64)
        buf.put(uniqBytes, 0, minOf(uniqBytes.size, 63))
        buf.position(4 + 128 + 64 + 64)
        buf.putShort(rd.size.toShort())
        buf.putShort(BUS_USB.toShort())
        buf.putInt(0x18D1) // Google vendor ID
        buf.putInt(product)
        buf.putInt(1)
        buf.putInt(0)
        buf.put(rd)
        raf.write(buf.array())
        raf
    }.getOrNull()

    private fun writeInputReport(raf: java.io.RandomAccessFile, report: ByteArray): Boolean = runCatching {
        val buf = java.nio.ByteBuffer.allocate(4 + 2 + report.size).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        buf.putInt(UHID_INPUT2)
        buf.putShort(report.size.toShort())
        buf.put(report)
        raf.write(buf.array())
        true
    }.getOrDefault(false)

    private fun destroy(fd: java.io.RandomAccessFile) {
        runCatching {
            val buf = java.nio.ByteBuffer.allocate(4).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            buf.putInt(UHID_DESTROY)
            fd.write(buf.array())
            fd.close()
        }
    }

    @Synchronized
    fun sendGamepadReport(buttons: Int, lx: Int, ly: Int, rx: Int, ry: Int, lt: Int, rt: Int): Boolean {
        if (!gamepadAttempted) {
            gamepadAttempted = true
            gamepadFd = openDevice("NectarLink Virtual Gamepad", 0x4EE8, GAMEPAD_RD)
            if (gamepadFd != null) removeWhenUnused()
        }
        val fd = gamepadFd ?: return false
        val report = java.nio.ByteBuffer.allocate(13).order(java.nio.ByteOrder.LITTLE_ENDIAN).apply {
            putShort(GamepadMapping.hidButtons(buttons).toShort())
            put(GamepadMapping.hat(buttons).toByte())
            putShort(lx.coerceIn(-32767, 32767).toShort())
            putShort(GamepadMapping.stickY(ly).toShort())
            putShort(rx.coerceIn(-32767, 32767).toShort())
            putShort(GamepadMapping.stickY(ry).toShort())
            put(lt.coerceIn(0, 255).toByte())
            put(rt.coerceIn(0, 255).toByte())
        }.array()
        lastReportAt = SystemClock.uptimeMillis()
        atRest = buttons == 0 && lx == 0 && ly == 0 && rx == 0 && ry == 0 && lt == 0 && rt == 0
        return writeInputReport(fd, report)
    }

    /**
     * Takes the gamepad off the phone after a minute without use, or games go on
     * showing a controller's buttons. The next state from the PC adds it again.
     */
    private fun removeWhenUnused() {
        lastReportAt = SystemClock.uptimeMillis()
        val mine = gamepadFd
        thread(isDaemon = true, name = "gamepad-unused") {
            while (true) {
                Thread.sleep(GAMEPAD_CHECK_MS)
                synchronized(this@UhidBridge) {
                    if (gamepadFd !== mine) return@thread
                    if (atRest && SystemClock.uptimeMillis() - lastReportAt >= GAMEPAD_UNUSED_MS) {
                        closeGamepad()
                        return@thread
                    }
                }
            }
        }
    }

    private fun closeGamepad() {
        gamepadFd?.let(::destroy)
        gamepadFd = null
        // The app comes back, or the PC's gamepad is used again: tried again then.
        gamepadAttempted = false
    }

    @Synchronized
    fun closeAll() {
        closeGamepad()
        closeMouse()
    }

    // 4-byte relative mouse: [buttons (3 bits), dx, dy, wheel].
    private val MOUSE_RD = byteArrayOf(
        0x05, 0x01, // Usage Page (Generic Desktop)
        0x09, 0x02, // Usage (Mouse)
        0xA1.toByte(), 0x01, // Collection (Application)
        0x09, 0x01, //   Usage (Pointer)
        0xA1.toByte(), 0x00, //   Collection (Physical)
        0x05, 0x09, //     Usage Page (Button)
        0x19, 0x01, //     Usage Minimum (1)
        0x29, 0x03, //     Usage Maximum (3)
        0x15, 0x00, //     Logical Minimum (0)
        0x25, 0x01, //     Logical Maximum (1)
        0x95.toByte(), 0x03, //     Report Count (3)
        0x75, 0x01, //     Report Size (1)
        0x81.toByte(), 0x02, //     Input (Data, Variable, Absolute)
        0x95.toByte(), 0x01, //     Report Count (1)
        0x75, 0x05, //     Report Size (5)
        0x81.toByte(), 0x03, //     Input (Constant)
        0x05, 0x01, //     Usage Page (Generic Desktop)
        0x09, 0x30, //     Usage (X)
        0x09, 0x31, //     Usage (Y)
        0x09, 0x38, //     Usage (Wheel)
        0x15, 0x81.toByte(), //     Logical Minimum (-127)
        0x25, 0x7F, //     Logical Maximum (127)
        0x75, 0x08, //     Report Size (8)
        0x95.toByte(), 0x03, //     Report Count (3)
        0x81.toByte(), 0x06, //     Input (Data, Variable, Relative)
        0xC0.toByte(), //   End Collection
        0xC0.toByte(), // End Collection
    )

    /** The device name, to find its pointer in `dumpsys input`. */
    const val MOUSE_NAME = "NectarLink Virtual Mouse"

    @Volatile private var mouseFd: java.io.RandomAccessFile? = null

    /** Whether the virtual mouse is there already. */
    val hasMouse: Boolean get() = mouseFd != null

    @Synchronized
    fun openMouse(): Boolean {
        if (mouseFd == null) mouseFd = openDevice(MOUSE_NAME, 0x4EE9, MOUSE_RD)
        return mouseFd != null
    }

    /** Paces the virtual mouse's reports so none are dropped on the way to Android. */
    private val mousePacer = ReportPacer()

    /** Moves by ([dx], [dy]) counts with [buttons] held, in reports of at most 127 each way. */
    @Synchronized
    fun mouse(dx: Int, dy: Int, buttons: Int, wheel: Int): Boolean {
        val fd = mouseFd ?: return false
        var x = dx
        var y = dy
        var w = wheel
        do {
            val sx = x.coerceIn(-127, 127)
            val sy = y.coerceIn(-127, 127)
            val sw = w.coerceIn(-127, 127)
            val report = byteArrayOf((buttons and 0x07).toByte(), sx.toByte(), sy.toByte(), sw.toByte())
            val wait = mousePacer.delayFor(System.nanoTime())
            if (wait > 0) Thread.sleep(wait / 1_000_000, (wait % 1_000_000).toInt())
            if (!writeInputReport(fd, report)) return false
            mousePacer.wrote(System.nanoTime())
            x -= sx
            y -= sy
            w -= sw
        } while (x != 0 || y != 0 || w != 0)
        return true
    }

    @Synchronized
    fun closeMouse() {
        mouseFd?.let(::destroy)
        mouseFd = null
    }
}
