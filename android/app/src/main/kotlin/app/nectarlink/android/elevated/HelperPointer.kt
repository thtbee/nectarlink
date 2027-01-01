// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.os.SystemClock
import kotlin.concurrent.thread

/**
 * The PC's mouse on the phone (#107): a virtual USB mouse, so Android
 * draws its own pointer. Android speeds a mouse up with how fast it moves,
 * so the PC couldn't tell where the pointer is; while the PC's mouse is
 * here, pointer acceleration is off (Android 16+'s
 * `mouse_pointer_acceleration_enabled`, given back after, also after the
 * helper stopped), and a count then moves the pointer a fixed distance,
 * measured once at the start. Android 15 has no such switch: there
 * [MouseBallistics] sends fewer counts as Android speeds them up (#1225).
 *
 * Lines: `FS <left|right|top|bottom> <0..1 along it>` starts, answered `FI <width> <height>
 * <pixels per count>` (zeros if it couldn't); `FM <dx> <dy> <buttons>
 * <wheel>` moves; `FW` is answered `FP <x> <y>` (-1 when unknown); `FX`
 * stops.
 */
internal object PointerFlow {
    private const val ACCELERATION = "mouse_pointer_acceleration_enabled"
    private val saved = java.io.File("/data/local/tmp/nectarlink-pointer-acceleration")
    // The main display's viewport: input devices without a display list
    // empty frames first.
    private val FRAME = Regex("""displayId=0,[^\n]*?logicalFrame=\[0, 0, (\d+), (\d+)\]""")

    /** Android 15's speeding up, undone while the PC's mouse is here; null elsewhere. */
    private var ballistics: MouseBallistics? = null
    /** Counts at rest the pointer still owes the PC, short of a whole count. */
    private var owedX = 0f
    private var owedY = 0f
    private var buttonsSent = 0

    /** Reports one move may send at most; past that, the rest is dropped rather than lag. */
    private const val MAX_REPORTS = 64
    /** Longer still than this, Android takes the pointer to have stopped: its next count moves at rest. */
    private const val AT_REST_MS = 45L
    /** Time for Android to take the last reports in before `dumpsys input` says where the pointer is. */
    private const val SETTLE_MS = 40L
    /** A new device may miss its first reports while Android adds it: it gets this long, or until it's listed. */
    private const val ADD_MS = 400L
    private const val ADD_CHECK_MS = 20L
    /** Android 14 and older have no switch for the acceleration, so there's nothing to turn off or give back. */
    private val HAS_ACCELERATION_SWITCH =
        android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM

    /**
     * What the last start measured, for a screen of [width] by [height]
     * at `pointer_speed` [speed]: pixels a count, Android 15's curve, and
     * whether the phone can say where its pointer is. With these known,
     * the pointer goes straight to where the PC's mouse came in.
     */
    private data class Measured(
        val speed: Int,
        val width: Int,
        val height: Int,
        val scale: Float,
        val curve: MouseBallistics.Curve?,
        val canSay: Boolean,
    )

    /** How long a single `dumpsys input` call may run before it is aborted. */
    private const val DUMP_INPUT_TIMEOUT_MS = 2_000L

    @Volatile private var measured: Measured? = null
    /** The number Android gave the last virtual mouse it listed. */
    private var lastMouseId: String? = null
    private val whereExecutor = java.util.concurrent.Executors.newSingleThreadExecutor { r ->
        Thread(r, "pointer-where").apply { isDaemon = true }
    }
    private val whereRunner = PointerWhereRunner(::where, whereExecutor)

    @Synchronized
    fun start(edge: String, y: Float): String {
        val facing = FacingEdge.parse(edge) ?: return "FI 0 0 0"
        whereRunner.cancel()
        ballistics = null
        owedX = 0f
        owedY = 0f
        buttonsSent = 0
        // Each of these runs a program, slow on some phones, so they run
        // while Android adds the mouse: the PC waits for the answer (#1411).
        var speed = 0
        val reading = thread(name = "pointer-settings") {
            if (HAS_ACCELERATION_SWITCH) {
                saveAcceleration()
                settings("put", ACCELERATION, "0")
            }
            speed = pointerSpeed()
        }
        val added = !UhidBridge.hasMouse
        if (!UhidBridge.openMouse()) {
            reading.join()
            restoreAcceleration()
            return "FI 0 0 0"
        }
        val size = screenOnceAdded(added)
        reading.join()
        if (size == null) {
            stop()
            return "FI 0 0 0"
        }
        // Android takes the device and the setting in just after it says so.
        Thread.sleep(SETTLE_MS)
        val (width, height) = size
        // The screen as that edge has it: across it, and along it.
        val across = facing.across(width, height)
        val length = facing.along(width, height)
        val target = PointerEntry.targetY(y, length)
        val top = PointerEntry.fromTop(target, length)
        val known = measured?.takeIf { it.speed == speed && it.width == width && it.height == height }
        // Into the corner of the edge facing the PC nearest where its
        // mouse came in, so the pointer first shows on that edge and
        // where it is is known without asking. (Not via the far corner:
        // the pointer would cross the screen before every handoff.)
        val corner = PointerEntry.toCorner(facing.first, top, across, length, known?.scale)
        val (cx, cy) = facing.turn(corner.first, corner.second)
        UhidBridge.mouse(cx, cy, 0, 0)
        // Where along the edge the pointer is now: in the corner, or at
        // the end of the probe the first time.
        val (m, from) = known?.let { it to PointerEntry.cornerY(top, length) }
            ?: measure(facing, speed, width, height, top)
            ?: run {
                stop()
                return "FI 0 0 0"
            }
        measured = m
        val evened = m.curve?.let(::MouseBallistics)
        // Along the edge to where the PC's mouse came in.
        along(facing.turn(0, PointerEntry.countsTo(from, target, m.scale)), evened)
        // Checked where Android can say: a report the phone lost, or a
        // count Android sped up, would leave the PC's reckoning off from
        // the first move.
        if (m.canSay) {
            Thread.sleep(SETTLE_MS)
            position()?.let { (px, py) ->
                val (off, at) = facing.turn(px, py)
                val (out, on) = PointerEntry.correction(off, at, facing.first, across, target, m.scale)
                if (out != 0 || on != 0) along(facing.turn(out, on), evened)
            }
        }
        ballistics = evened
        return "FI $width $height ${m.scale}"
    }

    /**
     * Pixels a count moves the pointer, from a probe along the edge out of
     * the corner it was pushed into, and how far along it the pointer is after
     * it; null if it didn't move (the phone isn't taking the virtual mouse).
     */
    private fun measure(facing: FacingEdge, speed: Int, width: Int, height: Int, top: Boolean): Pair<Measured, Float>? {
        val length = facing.along(width, height)
        // At rest first: Android 15 tells its curves apart by a count at rest.
        Thread.sleep(80)
        val before = position()
        val probe = PointerEntry.probeCounts(top, length)
        val (probeX, probeY) = facing.turn(0, probe)
        UhidBridge.mouse(probeX, probeY, 0, 0)
        Thread.sleep(150)
        val after = position()
        // Android 13 and older list no mouse position in `dumpsys input`
        // (#107): there the scale is what the pointer speed setting gives,
        // and `FW` answers unknown, so the PC trusts its own count.
        if (after == null) {
            val scale = speedScale(speed)
            val at = PointerEntry.cornerY(top, length) + probe * scale
            return Measured(speed, width, height, scale, null, canSay = false) to at
        }
        val from = before?.let { facing.turn(it.first, it.second).second } ?: PointerEntry.cornerY(top, length)
        val at = facing.turn(after.first, after.second).second
        val scale = PointerEntry.scaleFrom(from, at, probe) ?: return null
        // Android 15 speeds the pointer up with no way to turn it off
        // (#1225): moves are evened out here instead, when its pointer
        // moved as one of its own curves says a count at rest does.
        val android15 = android.os.Build.VERSION.SDK_INT == android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM
        val curve = if (android15) MouseBallistics.detect(scale, speed) else null
        return Measured(speed, width, height, scale, curve, canSay = true) to at
    }

    /** Moves by [counts], on Android 15 a report at a time at rest, so it goes exactly as far. */
    private fun along(counts: Pair<Int, Int>, evened: MouseBallistics?) {
        val (dx, dy) = counts
        if (evened == null) {
            UhidBridge.mouse(dx, dy, 0, 0)
            return
        }
        var x = dx
        var y = dy
        while (x != 0 || y != 0) {
            Thread.sleep(AT_REST_MS)
            val sx = x.coerceIn(-MouseBallistics.MAX_COUNTS, MouseBallistics.MAX_COUNTS)
            val sy = y.coerceIn(-MouseBallistics.MAX_COUNTS, MouseBallistics.MAX_COUNTS)
            UhidBridge.mouse(sx, sy, 0, 0)
            evened.sent(System.nanoTime(), sx, sy)
            x -= sx
            y -= sy
        }
    }

    @Synchronized
    fun move(dx: Int, dy: Int, buttons: Int, wheel: Int) {
        val evened = ballistics
        if (evened == null) {
            UhidBridge.mouse(dx, dy, buttons, wheel)
            return
        }
        owedX += dx
        owedY += dy
        var reports = 0
        while (reports < MAX_REPORTS) {
            val report = evened.next(System.nanoTime(), owedX, owedY) ?: break
            if (!UhidBridge.mouse(report.dx, report.dy, buttons, 0)) break
            owedX -= report.movedX
            owedY -= report.movedY
            reports++
        }
        if (reports == MAX_REPORTS) {
            owedX = 0f
            owedY = 0f
        }
        if (wheel != 0 || (reports == 0 && buttons != buttonsSent)) UhidBridge.mouse(0, 0, buttons, wheel)
        buttonsSent = buttons
    }

    fun where(): String = position()?.let { (x, y) -> "FP $x $y" } ?: PointerWhereRunner.UNKNOWN

    /** Answers a `FW` query off the input-injection thread so `FM` moves never stall (#1455). */
    fun whereAsync(reply: (String) -> Unit) {
        if (measured?.canSay == false) {
            reply(PointerWhereRunner.UNKNOWN)
            return
        }
        whereRunner.request(reply)
    }

    /**
     * Pixels per count from `pointer_speed` (-7 to 7), as Android's input
     * reader scales a mouse: 2^(speed / 4).
     */
    private fun speedScale(speed: Int): Float = Math.pow(2.0, speed / 4.0).toFloat()

    /** The pointer speed setting, -7 to 7. */
    private fun pointerSpeed(): Int = runCatching {
        val proc = Runtime.getRuntime().exec(arrayOf("settings", "get", "system", "pointer_speed"))
        proc.inputStream.bufferedReader().use { it.readText().trim() }.also { proc.waitFor() }.toInt()
    }.getOrDefault(0).coerceIn(-7, 7)

    @Synchronized
    fun stop() {
        whereRunner.cancel()
        ballistics = null
        UhidBridge.closeMouse()
        restoreAcceleration()
    }

    private fun saveAcceleration() {
        if (saved.exists()) return
        val now = runCatching {
            val proc = Runtime.getRuntime().exec(arrayOf("settings", "get", "system", ACCELERATION))
            proc.inputStream.bufferedReader().use { it.readText().trim() }.also { proc.waitFor() }
        }.getOrDefault("null")
        runCatching { saved.writeText(now) }
    }

    /** Gives the user's acceleration setting back, if it was changed. */
    fun restoreAcceleration() {
        val was = runCatching { saved.readText().trim() }.getOrNull() ?: return
        if (was == "null" || was.isEmpty()) settings("delete", ACCELERATION) else settings("put", ACCELERATION, was)
        saved.delete()
    }

    private fun settings(vararg args: String) {
        runCatching { Runtime.getRuntime().exec(arrayOf("settings", args[0], "system") + args.drop(1)).waitFor() }
    }

    private fun dumpInput(): String? = runCatching {
        val proc = ProcessBuilder("dumpsys", "input").redirectErrorStream(true).start()
        var output = ""
        val reader = thread(isDaemon = true, name = "dumpsys-input") {
            output = runCatching {
                proc.inputStream.bufferedReader().use { it.readText() }
            }.getOrDefault("")
        }
        if (!proc.waitFor(DUMP_INPUT_TIMEOUT_MS, java.util.concurrent.TimeUnit.MILLISECONDS)) {
            proc.destroyForcibly()
            return@runCatching null
        }
        reader.join(500)
        if (proc.exitValue() == 0) output else null
    }.getOrNull()

    /**
     * The screen's size, once Android lists the virtual mouse ([added] just
     * now), so its reports are read. After [ADD_MS] it goes on without:
     * some phones may list it another way.
     */
    private fun screenOnceAdded(added: Boolean): Pair<Int, Int>? {
        val until = SystemClock.uptimeMillis() + ADD_MS
        var size: Pair<Int, Int>? = null
        var listed = false
        while (true) {
            val dump = dumpInput()
            if (dump != null) {
                size = screen(dump) ?: size
                val id = PointerPositionParser.deviceIds(dump, UhidBridge.MOUSE_NAME)
                    .lastOrNull { !added || it != lastMouseId }
                if (id != null) {
                    lastMouseId = id
                    listed = true
                }
                if (listed && size != null) return size
            }
            val left = until - SystemClock.uptimeMillis()
            if (left <= 0) return size
            Thread.sleep(minOf(left, ADD_CHECK_MS))
        }
    }

    /** The screen's size as the pointer sees it (turned with the phone). */
    private fun screen(dump: String): Pair<Int, Int>? =
        FRAME.findAll(dump)
            .map { it.groupValues[1].toInt() to it.groupValues[2].toInt() }
            .firstOrNull { (w, h) -> w > 0 && h > 0 }

    /** Where the virtual mouse's pointer is, from `dumpsys input`. */
    private fun position(): Pair<Float, Float>? {
        val dump = dumpInput() ?: return null
        return PointerPositionParser.parse(dump, UhidBridge.MOUSE_NAME)
    }
}
