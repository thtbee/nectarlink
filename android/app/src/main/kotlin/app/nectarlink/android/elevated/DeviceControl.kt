// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.KeyEvent
import app.nectarlink.android.mirror.PcInput
import app.nectarlink.android.mirror.PhoneScreenShare
import app.nectarlink.core.DeviceInput
import app.nectarlink.core.MirrorInputEvent
import kotlin.math.roundToInt

/**
 * This tablet (or phone) as the target of another one's touchpad and
 * keyboard (#651), through the Elevated helper: a pointer of its own that
 * the touchpad moves (the one the PC's mouse uses beside a PC), clicks and
 * the wheel on it, named keys, and Unicode text (pasted when it isn't plain
 * ASCII). The pointer shows with the first input and goes after a minute
 * without any.
 */
object DeviceControl {
    private const val IDLE_MS = 60_000L

    /**
     * The long side, in logical pixels, of the PC screen the phone's touchpad
     * was tuned on: a move crosses the same share of a bigger screen here.
     */
    private const val PC_SCREEN_PX = 1920f

    /**
     * Windows' pointer acceleration, on by default, takes a touchpad-speed
     * move about half again as far as its counts; Android's is off while
     * the helper's pointer shows (and the phone's touchpad has its own).
     */
    private const val PC_ACCELERATION = 1.5f

    // Lazy, so the key table can be used (and unit tested) without a main looper.
    private val main by lazy { Handler(Looper.getMainLooper()) }
    private val lock = Any()

    /** Pointer counts per unit of the phone's motion, once the pointer shows. */
    private var scale = 0f
    /** [Elevated.pointerTurn] when it was shown for this: another turn means it has gone, or is a PC's. */
    private var turn = 0L
    private var carryX = 0f
    private var carryY = 0f
    private var carryWheel = 0f
    /** Bits: 1 left, 2 right, 4 middle. */
    private var buttons = 0

    private val idle = Runnable { stop() }

    /** Handles [input]; false when Elevated can't take it now. Not on the main thread. */
    fun handle(context: Context, input: DeviceInput): Boolean {
        // While another phone sees this screen every touchpad rests, whichever device's: that one
        // may only do what its question said, and nobody does it for it.
        if (PhoneScreenShare.state.value.shown != null) return true
        // Taken, but it presses nothing on NectarLink's own screens.
        if (!PcInput.takesFromTouchpad(context, input)) return true
        main.removeCallbacks(idle)
        main.postDelayed(idle, IDLE_MS)
        return when (input) {
            is DeviceInput.Move -> move(context, input.dx, input.dy)
            is DeviceInput.Button -> button(context, input.button, input.action)
            is DeviceInput.Scroll -> scroll(context, input.dy)
            is DeviceInput.Text -> typedPieces(input.text).all { Elevated.handle(MirrorInputEvent.Text(it)) }
            is DeviceInput.Key -> key(input.key, input.mods)
        }
    }

    /**
     * [text] as Elevated gets it. Plain ASCII goes a letter at a time, so a
     * word the keyboard suggested is typed like the letters were; Elevated
     * pastes anything longer than one letter through the tablet's clipboard,
     * where every chosen suggestion would land (#651). Other text (another
     * script, an emoji, a line break with more) is still pasted whole.
     */
    internal fun typedPieces(text: String): List<String> =
        if (text.length > 1 && text.all { it.code in 32..126 }) text.map { it.toString() } else listOf(text)

    /**
     * Pointer counts for one unit of the phone's motion (#651). The phone
     * sends what would move a PC's cursor that many pixels, its own touchpad
     * speed already in it; a PC then adds its pointer speed and acceleration.
     * Here the same move goes as far across the screen as on a
     * [PC_SCREEN_PX] one, scaled by this tablet's own pointer speed setting
     * ([speed], -7 to 7, as Android scales a mouse: 2^(speed / 4)) and
     * [PC_ACCELERATION]. [pixelsPerCount] is the helper's measure of how far
     * one count moves the pointer here, which already holds the speed
     * setting, so it's divided out.
     */
    internal fun countsPerUnit(pixelsPerCount: Float, width: Int, height: Int, speed: Int): Float {
        if (pixelsPerCount <= 0f) return 0f
        val screen = (maxOf(width, height) / PC_SCREEN_PX).coerceAtLeast(1f)
        val tabletSpeed = Math.pow(2.0, speed.coerceIn(-7, 7) / 4.0).toFloat()
        return screen * tabletSpeed * PC_ACCELERATION / pixelsPerCount
    }

    /** Android's pointer speed setting, -7 to 7 (0, the default, when it can't be read). */
    private fun pointerSpeed(context: Context): Int =
        runCatching { Settings.System.getInt(context.contentResolver, "pointer_speed", 0) }.getOrDefault(0)

    /** Counts per unit of motion, showing the pointer first when it isn't there yet. */
    private fun ensurePointer(context: Context): Float? = synchronized(lock) {
        if (scale > 0f && turn == Elevated.pointerTurn) return scale
        scale = 0f
        val info = Elevated.pointerStart("left", 0.5f) ?: return null
        scale = countsPerUnit(info.scale, info.width, info.height, pointerSpeed(context)).takeIf { it > 0f } ?: return null
        turn = Elevated.pointerTurn
        carryX = 0f
        carryY = 0f
        carryWheel = 0f
        buttons = 0
        scale
    }

    private fun move(context: Context, dx: Float, dy: Float): Boolean {
        val scale = ensurePointer(context) ?: return false
        val (cx, cy) = synchronized(lock) {
            val wantX = dx * scale + carryX
            val wantY = dy * scale + carryY
            val countX = wantX.toInt()
            val countY = wantY.toInt()
            carryX = wantX - countX
            carryY = wantY - countY
            countX to countY
        }
        if (cx == 0 && cy == 0) return true
        return Elevated.pointerMove(cx, cy, buttons, 0)
    }

    private fun button(context: Context, name: String, action: String): Boolean {
        ensurePointer(context) ?: return false
        val bit = when (name) {
            "left" -> 1
            "right" -> 2
            "middle" -> 4
            else -> return true
        }
        return when (action) {
            "down" -> Elevated.pointerMove(0, 0, synchronized(lock) { buttons = buttons or bit; buttons }, 0)
            "up" -> Elevated.pointerMove(0, 0, synchronized(lock) { buttons = buttons and bit.inv(); buttons }, 0)
            "click" -> {
                val held = synchronized(lock) { buttons }
                Elevated.pointerMove(0, 0, held or bit, 0) && Elevated.pointerMove(0, 0, held, 0)
            }
            else -> true
        }
    }

    /** Wheel notches; positive [dy] scrolls down, and Android's wheel up is positive. */
    private fun scroll(context: Context, dy: Float): Boolean {
        ensurePointer(context) ?: return false
        val notches = synchronized(lock) {
            val want = -dy + carryWheel
            val whole = want.roundToInt().coerceIn(-Byte.MAX_VALUE.toInt(), Byte.MAX_VALUE.toInt())
            carryWheel = want - whole
            whole
        }
        if (notches == 0) return true
        return Elevated.pointerMove(0, 0, buttons, notches)
    }

    private fun key(name: String, mods: List<String>): Boolean {
        if (name == "space" && mods.isEmpty()) return Elevated.handle(MirrorInputEvent.Text(" "))
        // Undo has no key of its own on Android: Ctrl+Z, as text fields take it.
        val (code, undo) = if (name == "undo") KeyEvent.KEYCODE_Z to true else (keyCode(name) ?: return true) to false
        var meta = if (undo) KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON else 0
        if ("ctrl" in mods) meta = meta or KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON
        if ("alt" in mods) meta = meta or KeyEvent.META_ALT_ON or KeyEvent.META_ALT_LEFT_ON
        if ("shift" in mods) meta = meta or KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON
        if ("win" in mods) meta = meta or KeyEvent.META_META_ON or KeyEvent.META_META_LEFT_ON
        return Elevated.keyCode(code, meta)
    }

    /** The tablet's key code for a named key from the phone's keyboard (`remote_keys`). */
    internal fun keyCode(name: String): Int? = when (name) {
        "enter" -> KeyEvent.KEYCODE_ENTER
        "backspace" -> KeyEvent.KEYCODE_DEL
        "delete" -> KeyEvent.KEYCODE_FORWARD_DEL
        "tab" -> KeyEvent.KEYCODE_TAB
        "escape" -> KeyEvent.KEYCODE_ESCAPE
        "space" -> KeyEvent.KEYCODE_SPACE
        "left" -> KeyEvent.KEYCODE_DPAD_LEFT
        "right" -> KeyEvent.KEYCODE_DPAD_RIGHT
        "up" -> KeyEvent.KEYCODE_DPAD_UP
        "down" -> KeyEvent.KEYCODE_DPAD_DOWN
        "home" -> KeyEvent.KEYCODE_MOVE_HOME
        "end" -> KeyEvent.KEYCODE_MOVE_END
        "page_up" -> KeyEvent.KEYCODE_PAGE_UP
        "page_down" -> KeyEvent.KEYCODE_PAGE_DOWN
        "copy" -> KeyEvent.KEYCODE_COPY
        "paste" -> KeyEvent.KEYCODE_PASTE
        "cut" -> KeyEvent.KEYCODE_CUT
        // The Windows key: the tablet's own home screen.
        "win" -> KeyEvent.KEYCODE_HOME
        else -> name.removePrefix("f").toIntOrNull()?.takeIf { name.startsWith("f") && it in 1..12 }
            ?.let { KeyEvent.KEYCODE_F1 + it - 1 }
    }

    /** The pointer goes: the other device stopped using this one. */
    fun stop() {
        val shown = synchronized(lock) {
            // A PC's mouse that came in since keeps its pointer.
            val was = scale > 0f && turn == Elevated.pointerTurn
            scale = 0f
            buttons = 0
            was
        }
        if (shown) Elevated.pointerStop()
    }
}
