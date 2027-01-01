// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import android.hardware.input.InputManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.core.content.edit
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.R
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlin.math.hypot
import kotlin.math.roundToInt

/** A physical game controller currently attached to the phone (USB-C or Bluetooth). */
@Immutable
internal data class ConnectedGamepad(
    val id: Int,
    val name: String,
    /** Its Back button may reach the app only as Android's Back ([PhysicalGamepadMapper.backIsAndroids]). */
    val backIsAndroids: Boolean = false,
)

/** Receives physical controller events dispatched by the host Activity before Compose focus. */
interface PhysicalGamepadEventHandler {
    fun onKeyEvent(event: KeyEvent): Boolean
    fun onGenericMotionEvent(event: MotionEvent): Boolean
}

/** Implemented by the host Activity to route physical controller events to the active screen. */
interface PhysicalGamepadInputHost {
    fun registerGamepadHandler(token: Any, handler: PhysicalGamepadEventHandler)
    fun unregisterGamepadHandler(token: Any)
}

internal val LocalPhysicalGamepadHost = staticCompositionLocalOf<PhysicalGamepadInputHost?> { null }

/** What the user picked under the Gamepad's name: how the on-screen pad looks and feels. */
internal data class GamepadOptions(
    /** Percent, one of [SIZES]. */
    val size: Int = 100,
    val vibration: Boolean = true,
    /** Triggers go down as far as the finger slides, rather than fully at once. */
    val partway: Boolean = false,
    /** It vibrates as games on the PC ask the controller to (#741). */
    val rumble: Boolean = true,
    /** How solid the pad is over the PC's picture, in percent, one of [VISIBILITIES]. */
    val visibility: Int = 66,
    /** How somebody arranged the Gamepad's parts, and those over the PC's picture, which has other room. */
    val arrangement: PadArrangement = PadArrangement.USUAL,
    val arrangementOverPicture: PadArrangement = PadArrangement.USUAL,
    /** The line that says how to hold it was there until the first touch. */
    val introSeen: Boolean = false,
) {
    companion object {
        val SIZES = PadLayout.SIZES.map { (it * 100).roundToInt() }

        /** Faint, medium and strong. */
        val VISIBILITIES = listOf(54, 66, 82)
    }
}

/**
 * Persisted preferences for the physical controller and immersion mode (#1308), stored in
 * `pc_viewer` beside the screen control and stylus preferences.
 */
internal object GamepadPrefs {
    internal const val PREFS = "pc_viewer"
    internal const val AUTO_HIDE_CONTROLS = "gamepad_auto_hide_controls"
    internal const val SIZE = "gamepad_size"
    internal const val VIBRATION = "gamepad_vibration"
    internal const val PARTWAY = "gamepad_triggers_partway"
    internal const val RUMBLE = "gamepad_rumble"
    internal const val VISIBILITY = "gamepad_visibility"
    internal const val ARRANGEMENT = "gamepad_arrangement"
    internal const val ARRANGEMENT_OVER_PICTURE = "gamepad_arrangement_over_picture"
    private const val INTRO_SEEN = "gamepad_intro_seen"

    internal interface Store {
        fun getBoolean(key: String, default: Boolean): Boolean
        fun putBoolean(key: String, value: Boolean)
        fun getInt(key: String, default: Int): Int
        fun putInt(key: String, value: Int)
        fun getString(key: String, default: String): String
        fun putString(key: String, value: String)
    }

    private class SharedStore(context: Context) : Store {
        private val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        override fun getBoolean(key: String, default: Boolean): Boolean = prefs.getBoolean(key, default)
        override fun putBoolean(key: String, value: Boolean) = prefs.edit { putBoolean(key, value) }
        override fun getInt(key: String, default: Int): Int = prefs.getInt(key, default)
        override fun putInt(key: String, value: Int) = prefs.edit { putInt(key, value) }
        override fun getString(key: String, default: String): String = prefs.getString(key, null) ?: default
        override fun putString(key: String, value: String) = prefs.edit { putString(key, value) }
    }

    @Volatile
    private var current: MutableStateFlow<Boolean>? = null

    private fun store(context: Context): Store = SharedStore(context)

    private fun flow(context: Context): MutableStateFlow<Boolean> =
        current ?: synchronized(this) {
            current ?: MutableStateFlow(loadAutoHide(store(context))).also { current = it }
        }

    fun autoHideControls(context: Context): StateFlow<Boolean> = flow(context).asStateFlow()

    fun setAutoHideControls(context: Context, enabled: Boolean) {
        saveAutoHide(store(context), enabled)
        flow(context).value = enabled
    }

    @Volatile
    private var currentOptions: MutableStateFlow<GamepadOptions>? = null

    private fun optionsFlow(context: Context): MutableStateFlow<GamepadOptions> =
        currentOptions ?: synchronized(this) {
            currentOptions ?: MutableStateFlow(loadOptions(store(context))).also { currentOptions = it }
        }

    fun options(context: Context): StateFlow<GamepadOptions> = optionsFlow(context).asStateFlow()

    fun setOptions(context: Context, options: GamepadOptions) {
        saveOptions(store(context), options)
        optionsFlow(context).value = options
    }

    /** Reads the options again after something else wrote them (an imported settings file). */
    fun reloadOptions(context: Context) {
        optionsFlow(context).value = loadOptions(store(context))
    }

    internal fun loadOptions(store: Store): GamepadOptions {
        val usual = GamepadOptions()
        val vibration = store.getBoolean(VIBRATION, usual.vibration)
        return GamepadOptions(
            size = store.getInt(SIZE, usual.size).takeIf { it in GamepadOptions.SIZES } ?: usual.size,
            vibration = vibration,
            partway = store.getBoolean(PARTWAY, usual.partway),
            // Somebody who turned the buttons' vibration off before there was rumble gets none.
            rumble = store.getBoolean(RUMBLE, vibration),
            visibility = store.getInt(VISIBILITY, usual.visibility).takeIf { it in GamepadOptions.VISIBILITIES } ?: usual.visibility,
            arrangement = PadArrangement.read(store.getString(ARRANGEMENT, "")) ?: PadArrangement.USUAL,
            arrangementOverPicture = PadArrangement.read(store.getString(ARRANGEMENT_OVER_PICTURE, "")) ?: PadArrangement.USUAL,
            introSeen = store.getBoolean(INTRO_SEEN, usual.introSeen),
        )
    }

    internal fun saveOptions(store: Store, options: GamepadOptions) {
        store.putInt(SIZE, options.size)
        store.putBoolean(VIBRATION, options.vibration)
        store.putBoolean(PARTWAY, options.partway)
        store.putBoolean(RUMBLE, options.rumble)
        store.putInt(VISIBILITY, options.visibility)
        store.putString(ARRANGEMENT, options.arrangement.write())
        store.putString(ARRANGEMENT_OVER_PICTURE, options.arrangementOverPicture.write())
        store.putBoolean(INTRO_SEEN, options.introSeen)
    }

    internal fun loadAutoHide(store: Store): Boolean = store.getBoolean(AUTO_HIDE_CONTROLS, false)

    internal fun saveAutoHide(store: Store, enabled: Boolean) {
        store.putBoolean(AUTO_HIDE_CONTROLS, enabled)
    }
}

/**
 * Pure mapping from Android [InputDevice], [KeyEvent], and [MotionEvent] values to NectarLink's
 * XInput-layout [PadSnapshot] (`docs/protocol/remote.md` §3.1).
 */
internal object PhysicalGamepadMapper {
    /** Default radial dead zone for analog sticks (matches [GamepadMath.STICK_DEAD_ZONE]). */
    const val DEFAULT_STICK_DEAD_ZONE = 0.08f

    /** Cap on device-reported flat zone so a misbehaving HID descriptor never kills a stick. */
    const val MAX_DEAD_ZONE = 0.25f

    /** Small dead zone for analog triggers so resting noise does not send LT/RT = 1. */
    const val TRIGGER_DEAD_ZONE = 0.02f

    /** Threshold for turning hat axes (`AXIS_HAT_X`/`AXIS_HAT_Y`) into D-pad bits. */
    const val HAT_THRESHOLD = 0.5f

    /** Wait this long after manually showing controls before auto-hide hides them again. */
    const val AUTO_HIDE_GRACE_MS = 3_000L

    /** Whether [device] is a physical game controller attached to the phone. */
    fun isGamepadDevice(device: InputDevice?): Boolean {
        if (device == null || device.isVirtual || device.id <= 0) return false
        return isGamepadSources(device.sources)
    }

    /** Exact bitmask check: `SOURCE_GAMEPAD` includes `SOURCE_CLASS_BUTTON` (`0x01`). */
    fun isGamepadSources(sources: Int): Boolean =
        (sources and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD ||
            (sources and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK

    /**
     * Whether Android keeps a controller's Back button for itself: from Android 13, with the
     * manifest's `enableOnBackInvokedCallback`, it turns every `KEYCODE_BACK` into a Back before
     * the app sees the key. Most controllers send `KEYCODE_BUTTON_SELECT` and don't have the key.
     */
    fun backIsAndroids(sdk: Int, hasBackKey: Boolean): Boolean =
        sdk >= Build.VERSION_CODES.TIRAMISU && hasBackKey

    /** Lists all currently attached physical game controllers in system order. */
    fun connectedGamepads(inputManager: InputManager?): List<ConnectedGamepad> {
        val ids = inputManager?.inputDeviceIds ?: return emptyList()
        val result = ArrayList<ConnectedGamepad>()
        for (id in ids) {
            val device = inputManager.getInputDevice(id) ?: continue
            if (isGamepadDevice(device)) {
                val name = device.name?.trim().orEmpty()
                val backKey = runCatching { device.hasKeys(KeyEvent.KEYCODE_BACK)[0] }.getOrDefault(false)
                result += ConnectedGamepad(id, name, backIsAndroids(Build.VERSION.SDK_INT, backKey))
            }
        }
        return result
    }

    /**
     * Maps normalized Android stick axes (`x` right, `y` down, in `-1..1`) to XInput stick
     * coordinates (`x` right, `y` up, in `-32767..32767`) with a radial dead zone.
     */
    fun mapStick(x: Float, y: Float, flatX: Float = 0f, flatY: Float = 0f): Pair<Int, Int> {
        if (!x.isFinite() || !y.isFinite()) return 0 to 0
        val dz = maxOf(
            DEFAULT_STICK_DEAD_ZONE,
            flatX.takeIf { it.isFinite() && it > 0f } ?: 0f,
            flatY.takeIf { it.isFinite() && it > 0f } ?: 0f,
        ).coerceIn(0f, MAX_DEAD_ZONE)
        val mag = hypot(x, y)
        if (!mag.isFinite() || mag <= dz) return 0 to 0
        val clamped = minOf(mag, 1f)
        val scaled = (clamped - dz) / (1f - dz)
        val ux = x / mag
        val uy = -y / mag
        return (ux * scaled * 32767f).roundToInt().coerceIn(-32767, 32767) to
            (uy * scaled * 32767f).roundToInt().coerceIn(-32767, 32767)
    }

    /**
     * Maps an Android analog trigger axis (`AXIS_LTRIGGER`, `AXIS_RTRIGGER`, `AXIS_BRAKE`,
     * `AXIS_GAS`) into XInput's `0..255` range. Supports both standard `0..1` ranges and
     * `-1..1` ranges declared via [InputDevice.MotionRange].
     */
    fun mapTrigger(raw: Float, min: Float = 0f, max: Float = 1f, flat: Float = 0f): Int {
        if (!raw.isFinite()) return 0
        val normalized = if (min.isFinite() && max.isFinite() && min < -0.5f && max > 0.5f && max > min) {
            ((raw - min) / (max - min)).coerceIn(0f, 1f)
        } else {
            raw.coerceIn(0f, 1f)
        }
        val dz = maxOf(
            TRIGGER_DEAD_ZONE,
            flat.takeIf { it.isFinite() && it > 0f } ?: 0f,
        ).coerceIn(0f, MAX_DEAD_ZONE)
        if (normalized <= dz) return 0
        val scaled = (normalized - dz) / (1f - dz)
        return (scaled * 255f).roundToInt().coerceIn(0, 255)
    }

    /** Maps Android `AXIS_HAT_X` / `AXIS_HAT_Y` into XInput D-pad bits. */
    fun mapHat(hatX: Float, hatY: Float): Int {
        var bits = 0
        if (hatX.isFinite()) {
            if (hatX <= -HAT_THRESHOLD) bits = bits or PadSnapshot.LEFT
            if (hatX >= HAT_THRESHOLD) bits = bits or PadSnapshot.RIGHT
        }
        if (hatY.isFinite()) {
            if (hatY <= -HAT_THRESHOLD) bits = bits or PadSnapshot.UP
            if (hatY >= HAT_THRESHOLD) bits = bits or PadSnapshot.DOWN
        }
        return bits
    }

    /** Maps a digital Android [KeyEvent] keycode to its XInput button bit(s), or 0 if not a button bit. */
    fun keyCodeToButtonBit(keyCode: Int, fromGamepadDevice: Boolean): Int = when (keyCode) {
        KeyEvent.KEYCODE_BUTTON_A -> PadSnapshot.A
        KeyEvent.KEYCODE_BUTTON_B -> PadSnapshot.B
        KeyEvent.KEYCODE_BUTTON_X -> PadSnapshot.X
        KeyEvent.KEYCODE_BUTTON_Y -> PadSnapshot.Y
        KeyEvent.KEYCODE_BUTTON_L1 -> PadSnapshot.LB
        KeyEvent.KEYCODE_BUTTON_R1 -> PadSnapshot.RB
        KeyEvent.KEYCODE_BUTTON_THUMBL -> PadSnapshot.LTHUMB
        KeyEvent.KEYCODE_BUTTON_THUMBR -> PadSnapshot.RTHUMB
        KeyEvent.KEYCODE_BUTTON_START -> PadSnapshot.START
        KeyEvent.KEYCODE_BUTTON_SELECT -> PadSnapshot.BACK
        KeyEvent.KEYCODE_BACK -> if (fromGamepadDevice) PadSnapshot.BACK else 0
        KeyEvent.KEYCODE_BUTTON_MODE -> PadSnapshot.GUIDE
        else -> 0
    }

    /** Maps a digital D-pad keycode to XInput D-pad bit(s), or 0 if not a D-pad key. */
    fun keyCodeToDpadBits(keyCode: Int): Int = when (keyCode) {
        KeyEvent.KEYCODE_DPAD_UP -> PadSnapshot.UP
        KeyEvent.KEYCODE_DPAD_DOWN -> PadSnapshot.DOWN
        KeyEvent.KEYCODE_DPAD_LEFT -> PadSnapshot.LEFT
        KeyEvent.KEYCODE_DPAD_RIGHT -> PadSnapshot.RIGHT
        KeyEvent.KEYCODE_DPAD_UP_LEFT -> PadSnapshot.UP or PadSnapshot.LEFT
        KeyEvent.KEYCODE_DPAD_UP_RIGHT -> PadSnapshot.UP or PadSnapshot.RIGHT
        KeyEvent.KEYCODE_DPAD_DOWN_LEFT -> PadSnapshot.DOWN or PadSnapshot.LEFT
        KeyEvent.KEYCODE_DPAD_DOWN_RIGHT -> PadSnapshot.DOWN or PadSnapshot.RIGHT
        else -> 0
    }

    /** Keys the phone itself should keep handling even if a controller has them (volume, media, power). */
    fun isSystemPassthroughKey(keyCode: Int): Boolean = when (keyCode) {
        KeyEvent.KEYCODE_VOLUME_UP,
        KeyEvent.KEYCODE_VOLUME_DOWN,
        KeyEvent.KEYCODE_VOLUME_MUTE,
        KeyEvent.KEYCODE_POWER,
        KeyEvent.KEYCODE_HOME,
        KeyEvent.KEYCODE_APP_SWITCH,
        KeyEvent.KEYCODE_CAMERA,
        KeyEvent.KEYCODE_HEADSETHOOK,
        KeyEvent.KEYCODE_MEDIA_PLAY,
        KeyEvent.KEYCODE_MEDIA_PAUSE,
        KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE,
        KeyEvent.KEYCODE_MEDIA_NEXT,
        KeyEvent.KEYCODE_MEDIA_PREVIOUS,
        KeyEvent.KEYCODE_MEDIA_STOP,
        -> true
        else -> false
    }

    /**
     * Whether [keyCode] from a gamepad should be consumed so Android does not move Compose
     * focus, click buttons, or trigger Back navigation.
     */
    fun isConsumedGamepadKey(keyCode: Int, fromGamepadDevice: Boolean): Boolean {
        if (!fromGamepadDevice || isSystemPassthroughKey(keyCode)) return false
        return keyCodeToButtonBit(keyCode, fromGamepadDevice = true) != 0 ||
            keyCodeToDpadBits(keyCode) != 0 ||
            keyCode == KeyEvent.KEYCODE_BUTTON_L2 ||
            keyCode == KeyEvent.KEYCODE_BUTTON_R2 ||
            KeyEvent.isGamepadButton(keyCode)
    }

    /** Whether auto-hide should hide controls on this physical controller input. Never while someone is [choosing] in the options. */
    fun shouldAutoHide(
        autoHideEnabled: Boolean,
        currentlyHidden: Boolean,
        choosing: Boolean,
        activePhysicalInput: Boolean,
        nowMs: Long,
        revealedManuallyAtMs: Long,
        graceMs: Long = AUTO_HIDE_GRACE_MS,
    ): Boolean =
        autoHideEnabled &&
            !currentlyHidden &&
            !choosing &&
            activePhysicalInput &&
            (revealedManuallyAtMs == 0L || nowMs - revealedManuallyAtMs >= graceMs)
}

/** Outcome of processing one Android [KeyEvent] or [MotionEvent]. */
internal data class PhysicalGamepadResult(
    /** True when the event came from a physical controller and was consumed. */
    val consumed: Boolean,
    /** Current combined state of the active physical controller. */
    val snapshot: PadSnapshot,
    /** True when [snapshot] changed compared to before this event. */
    val changed: Boolean,
    /** True when the change is sent without coalescing ([PadSnapshot.isUrgentAfter]). */
    val urgent: Boolean,
    /** True when the event carries real controller activity (not just neutral noise). */
    val activeInput: Boolean,
)

/**
 * Stateful tracker for one or more attached physical Android game controllers.
 *
 * The PC currently plugs in one virtual Xbox 360 controller per phone (`docs/protocol/remote.md`
 * §3.1). When several controllers (or phantom Android joystick devices) are connected, the
 * first connected controller is active; if another controller receives active input while the
 * current one is at neutral, ownership seamlessly moves to the controller being pressed.
 * Disconnecting the active controller immediately releases all held buttons and axes.
 */
internal class PhysicalGamepadTracker(
    private val deviceResolver: (Int) -> InputDevice? = InputDevice::getDevice,
) {
    private class DeviceState {
        var buttonBits: Int = 0
        var keyDpadBits: Int = 0
        var hatDpadBits: Int = 0
        var analogLt: Int = 0
        var analogRt: Int = 0
        var seenAnalogLt: Boolean = false
        var seenAnalogRt: Boolean = false
        var digitalLt: Boolean = false
        var digitalRt: Boolean = false
        var lx: Int = 0
        var ly: Int = 0
        var rx: Int = 0
        var ry: Int = 0

        fun toSnapshot(): PadSnapshot {
            val lt = if (seenAnalogLt) analogLt else if (digitalLt) 255 else 0
            val rt = if (seenAnalogRt) analogRt else if (digitalRt) 255 else 0
            return PadSnapshot(
                buttons = (buttonBits or keyDpadBits or hatDpadBits) and PadSnapshot.RESERVED_BIT.inv(),
                lt = lt,
                rt = rt,
                lx = lx,
                ly = ly,
                rx = rx,
                ry = ry,
            )
        }
    }

    private val devices = LinkedHashMap<Int, DeviceState>()
    var activeDeviceId: Int? = null
        private set

    var snapshot: PadSnapshot = PadSnapshot()
        private set

    /** Synchronizes the set of connected controller IDs (e.g. initial scan). */
    fun syncDevices(connectedIds: Collection<Int>): Boolean {
        val keep = connectedIds.toSet()
        var changed = false
        val it = devices.keys.iterator()
        while (it.hasNext()) {
            val id = it.next()
            if (id !in keep) {
                it.remove()
                if (activeDeviceId == id) {
                    activeDeviceId = null
                    changed = true
                }
            }
        }
        for (id in connectedIds) {
            devices.getOrPut(id) { DeviceState() }
        }
        if (activeDeviceId == null) {
            activeDeviceId = devices.keys.firstOrNull()
        }
        val next = activeDeviceId?.let { devices[it]?.toSnapshot() } ?: PadSnapshot()
        if (next != snapshot) {
            snapshot = next
            changed = true
        }
        return changed
    }

    fun onDeviceAdded(deviceId: Int) {
        if (deviceId <= 0) return
        devices.getOrPut(deviceId) { DeviceState() }
        if (activeDeviceId == null) {
            activeDeviceId = deviceId
        }
    }

    /**
     * Removes [deviceId] and returns the new [PadSnapshot] if removing the active controller
     * released any held inputs, or `null` if the snapshot did not change.
     */
    fun onDeviceRemoved(deviceId: Int): PadSnapshot? {
        devices.remove(deviceId)
        if (activeDeviceId != deviceId) return null
        activeDeviceId = devices.keys.firstOrNull()
        val next = activeDeviceId?.let { devices[it]?.toSnapshot() } ?: PadSnapshot()
        if (next == snapshot) return null
        snapshot = next
        return next
    }

    /**
     * Holds or lets go of Back on the active controller, for a press Android kept
     * ([GamepadBackHandler]). The new [PadSnapshot], or `null` if nothing changed.
     */
    fun setBack(pressed: Boolean): PadSnapshot? {
        val state = activeDeviceId?.let { devices[it] } ?: return null
        state.buttonBits = if (pressed) {
            state.buttonBits or PadSnapshot.BACK
        } else {
            state.buttonBits and PadSnapshot.BACK.inv()
        }
        val next = state.toSnapshot()
        if (next == snapshot) return null
        snapshot = next
        return next
    }

    /** Clears all held inputs (for example when the screen pauses or closes). */
    fun reset(): PadSnapshot {
        for (state in devices.values) {
            state.buttonBits = 0
            state.keyDpadBits = 0
            state.hatDpadBits = 0
            state.analogLt = 0
            state.analogRt = 0
            state.digitalLt = false
            state.digitalRt = false
            state.lx = 0
            state.ly = 0
            state.rx = 0
            state.ry = 0
        }
        snapshot = PadSnapshot()
        return snapshot
    }

    private fun resolveDevice(deviceId: Int, eventDevice: InputDevice?): InputDevice? =
        if (deviceId > 0) deviceResolver(deviceId) ?: eventDevice else eventDevice

    private fun isGamepadKeyEvent(event: KeyEvent): Boolean {
        val device = resolveDevice(event.deviceId, event.device)
        if (device != null) {
            return PhysicalGamepadMapper.isGamepadDevice(device)
        }
        // Synthetic unit-test KeyEvents may have no InputDevice attached.
        return event.deviceId >= 0 && PhysicalGamepadMapper.isGamepadSources(event.source)
    }

    private fun isGamepadMotionEvent(event: MotionEvent): Boolean {
        if (event.actionMasked != MotionEvent.ACTION_MOVE) return false
        val src = event.source
        if ((src and InputDevice.SOURCE_CLASS_JOYSTICK) == 0 &&
            (src and InputDevice.SOURCE_GAMEPAD) != InputDevice.SOURCE_GAMEPAD
        ) {
            return false
        }
        val device = resolveDevice(event.deviceId, event.device)
        if (device != null) {
            return PhysicalGamepadMapper.isGamepadDevice(device)
        }
        return event.deviceId >= 0 && PhysicalGamepadMapper.isGamepadSources(src)
    }

    private fun selectOwner(deviceId: Int, candidateHasInput: Boolean): DeviceState? {
        val currentId = activeDeviceId
        if (currentId == null) {
            activeDeviceId = deviceId
            return devices.getOrPut(deviceId) { DeviceState() }
        }
        if (currentId == deviceId) {
            return devices.getOrPut(deviceId) { DeviceState() }
        }
        // Another controller sent input: switch to it only when the current controller is neutral
        // and the new controller is actually being pressed.
        val currentState = devices[currentId]
        if (candidateHasInput && (currentState == null || currentState.toSnapshot().isNeutral)) {
            activeDeviceId = deviceId
            return devices.getOrPut(deviceId) { DeviceState() }
        }
        return null
    }

    fun onKeyEvent(event: KeyEvent): PhysicalGamepadResult {
        val fromGamepad = isGamepadKeyEvent(event)
        if (!PhysicalGamepadMapper.isConsumedGamepadKey(event.keyCode, fromGamepad)) {
            return PhysicalGamepadResult(
                consumed = false,
                snapshot = snapshot,
                changed = false,
                urgent = false,
                activeInput = false,
            )
        }
        val action = event.action
        if (action != KeyEvent.ACTION_DOWN && action != KeyEvent.ACTION_UP) {
            return PhysicalGamepadResult(
                consumed = true,
                snapshot = snapshot,
                changed = false,
                urgent = false,
                activeInput = false,
            )
        }
        if (action == KeyEvent.ACTION_DOWN && event.repeatCount > 0) {
            // Consume key repeats so Android does not fire repeat navigation, without re-sending.
            return PhysicalGamepadResult(
                consumed = true,
                snapshot = snapshot,
                changed = false,
                urgent = false,
                activeInput = true,
            )
        }
        val pressed = action == KeyEvent.ACTION_DOWN
        val state = selectOwner(event.deviceId, candidateHasInput = pressed) ?: return PhysicalGamepadResult(
            consumed = true,
            snapshot = snapshot,
            changed = false,
            urgent = false,
            activeInput = false,
        )
        val before = snapshot
        val buttonBit = PhysicalGamepadMapper.keyCodeToButtonBit(event.keyCode, fromGamepadDevice = true)
        val dpadBits = PhysicalGamepadMapper.keyCodeToDpadBits(event.keyCode)
        when {
            buttonBit != 0 -> {
                state.buttonBits = if (pressed) state.buttonBits or buttonBit else state.buttonBits and buttonBit.inv()
            }
            dpadBits != 0 -> {
                state.keyDpadBits = if (pressed) state.keyDpadBits or dpadBits else state.keyDpadBits and dpadBits.inv()
            }
            event.keyCode == KeyEvent.KEYCODE_BUTTON_L2 -> state.digitalLt = pressed
            event.keyCode == KeyEvent.KEYCODE_BUTTON_R2 -> state.digitalRt = pressed
        }
        val after = state.toSnapshot()
        snapshot = after
        val changed = after != before
        return PhysicalGamepadResult(
            consumed = true,
            snapshot = after,
            changed = changed,
            urgent = changed,
            activeInput = pressed || !after.isNeutral,
        )
    }

    fun onGenericMotionEvent(event: MotionEvent): PhysicalGamepadResult {
        if (!isGamepadMotionEvent(event)) {
            return PhysicalGamepadResult(
                consumed = false,
                snapshot = snapshot,
                changed = false,
                urgent = false,
                activeInput = false,
            )
        }
        val device = resolveDevice(event.deviceId, event.device)
        val source = event.source

        fun range(axis: Int): InputDevice.MotionRange? =
            device?.getMotionRange(axis, source) ?: device?.getMotionRange(axis)

        fun flat(axis: Int): Float = range(axis)?.flat ?: 0f

        val (lx, ly) = PhysicalGamepadMapper.mapStick(
            x = event.getAxisValue(MotionEvent.AXIS_X),
            y = event.getAxisValue(MotionEvent.AXIS_Y),
            flatX = flat(MotionEvent.AXIS_X),
            flatY = flat(MotionEvent.AXIS_Y),
        )

        val hasZ = range(MotionEvent.AXIS_Z) != null || range(MotionEvent.AXIS_RZ) != null
        val hasRx = range(MotionEvent.AXIS_RX) != null || range(MotionEvent.AXIS_RY) != null
        val rawZ = event.getAxisValue(MotionEvent.AXIS_Z)
        val rawRz = event.getAxisValue(MotionEvent.AXIS_RZ)
        val rawRx = event.getAxisValue(MotionEvent.AXIS_RX)
        val rawRy = event.getAxisValue(MotionEvent.AXIS_RY)
        // Use AXIS_RX/AXIS_RY only when the controller does not declare AXIS_Z/AXIS_RZ,
        // because DualShock/DualSense expose triggers on AXIS_RX/AXIS_RY alongside AXIS_Z/AXIS_RZ.
        val useRxForRightStick = when {
            device != null -> !hasZ && hasRx
            else -> rawZ == 0f && rawRz == 0f && (rawRx != 0f || rawRy != 0f)
        }
        val (rx, ry) = if (useRxForRightStick) {
            PhysicalGamepadMapper.mapStick(rawRx, rawRy, flat(MotionEvent.AXIS_RX), flat(MotionEvent.AXIS_RY))
        } else {
            PhysicalGamepadMapper.mapStick(rawZ, rawRz, flat(MotionEvent.AXIS_Z), flat(MotionEvent.AXIS_RZ))
        }

        val hatBits = PhysicalGamepadMapper.mapHat(
            hatX = event.getAxisValue(MotionEvent.AXIS_HAT_X),
            hatY = event.getAxisValue(MotionEvent.AXIS_HAT_Y),
        )

        fun readTrigger(axis: Int): Int {
            val r = range(axis)
            val raw = event.getAxisValue(axis)
            return if (r != null) {
                PhysicalGamepadMapper.mapTrigger(raw, min = r.min, max = r.max, flat = r.flat)
            } else {
                PhysicalGamepadMapper.mapTrigger(raw)
            }
        }

        val lt = maxOf(readTrigger(MotionEvent.AXIS_LTRIGGER), readTrigger(MotionEvent.AXIS_BRAKE))
        val rt = maxOf(readTrigger(MotionEvent.AXIS_RTRIGGER), readTrigger(MotionEvent.AXIS_GAS))

        val candidateHasInput = lx != 0 || ly != 0 || rx != 0 || ry != 0 || hatBits != 0 || lt != 0 || rt != 0
        val state = selectOwner(event.deviceId, candidateHasInput = candidateHasInput) ?: return PhysicalGamepadResult(
            consumed = true,
            snapshot = snapshot,
            changed = false,
            urgent = false,
            activeInput = false,
        )

        val before = snapshot
        state.lx = lx
        state.ly = ly
        state.rx = rx
        state.ry = ry
        state.hatDpadBits = hatBits
        state.analogLt = lt
        state.analogRt = rt
        if (lt > 0) state.seenAnalogLt = true
        if (rt > 0) state.seenAnalogRt = true

        val after = state.toSnapshot()
        snapshot = after
        val changed = after != before
        return PhysicalGamepadResult(
            consumed = true,
            snapshot = after,
            changed = changed,
            urgent = after.isUrgentAfter(before),
            activeInput = candidateHasInput,
        )
    }
}

/** Live state exposed by [rememberPhysicalGamepadBridge]. */
internal data class PhysicalGamepadBridgeState(
    val connectedDevices: List<ConnectedGamepad>,
    val snapshot: PadSnapshot,
    val lastActivityMs: Long,
    /** Presses the controller's Back on the PC once. */
    val tapBack: () -> Unit = {},
) {
    val hasController: Boolean get() = connectedDevices.isNotEmpty()
    val backIsAndroids: Boolean get() = connectedDevices.any { it.backIsAndroids }
    val primaryName: String? get() = connectedDevices.firstOrNull()?.name?.takeIf { it.isNotBlank() }
}

/**
 * Watches physical game controllers via [InputManager] and intercepts their [KeyEvent]s and
 * [MotionEvent]s through [LocalPhysicalGamepadHost] while [enabled] and the lifecycle is at least
 * `STARTED`.
 *
 * Calls [onSnapshotChanged] synchronously on every change so button presses reach the PC without
 * waiting for a recomposition frame.
 */
@Composable
internal fun rememberPhysicalGamepadBridge(
    enabled: Boolean,
    trackSnapshotState: Boolean = true,
    onActiveInput: (nowMs: Long) -> Unit = {},
    onSnapshotChanged: (snapshot: PadSnapshot, urgent: Boolean, activeInput: Boolean) -> Unit,
): PhysicalGamepadBridgeState {
    val context = LocalContext.current
    val host = LocalPhysicalGamepadHost.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    // Not collectAsStateWithLifecycle: that stops looking just as the state falls below STARTED.
    val lifecycleState by lifecycle.currentStateFlow.collectAsState()
    val active = enabled && lifecycleState.isAtLeast(Lifecycle.State.STARTED)
    val windowFocused = LocalWindowInfo.current.isWindowFocused

    val tracker = remember { PhysicalGamepadTracker() }
    val token = remember { Any() }
    // Looked up at once, so the screen doesn't turn one way and then the other as it opens.
    var connected by remember {
        val now = if (enabled) {
            PhysicalGamepadMapper.connectedGamepads(context.getSystemService(InputManager::class.java))
        } else {
            emptyList()
        }
        mutableStateOf(now)
    }
    var snapshot by remember { mutableStateOf(PadSnapshot()) }
    var lastActivityMs by remember { mutableLongStateOf(0L) }
    val latestCallback by rememberUpdatedState(onSnapshotChanged)
    val latestOnActive by rememberUpdatedState(onActiveInput)
    val latestTrackSnapshot by rememberUpdatedState(trackSnapshotState)

    // Watch USB-C / Bluetooth controller connect & disconnect events.
    DisposableEffect(context, enabled) {
        if (!enabled) {
            connected = emptyList()
            val hadInput = !tracker.snapshot.isNeutral
            val cleared = tracker.reset()
            if (latestTrackSnapshot) snapshot = cleared
            if (hadInput) {
                latestCallback(cleared, true, false)
            }
            return@DisposableEffect onDispose {}
        }
        val inputManager = context.getSystemService(InputManager::class.java)
        fun refresh() {
            val list = PhysicalGamepadMapper.connectedGamepads(inputManager)
            connected = list
            if (tracker.syncDevices(list.map { it.id })) {
                val updated = tracker.snapshot
                if (latestTrackSnapshot) snapshot = updated
                latestCallback(updated, true, false)
            }
        }
        refresh()
        val listener = object : InputManager.InputDeviceListener {
            override fun onInputDeviceAdded(deviceId: Int) {
                val dev = inputManager?.getInputDevice(deviceId)
                if (PhysicalGamepadMapper.isGamepadDevice(dev)) {
                    tracker.onDeviceAdded(deviceId)
                    refresh()
                }
            }

            override fun onInputDeviceRemoved(deviceId: Int) {
                val released = tracker.onDeviceRemoved(deviceId)
                connected = PhysicalGamepadMapper.connectedGamepads(inputManager)
                if (released != null) {
                    if (latestTrackSnapshot) snapshot = released
                    latestCallback(released, true, false)
                }
            }

            override fun onInputDeviceChanged(deviceId: Int) {
                refresh()
            }
        }
        inputManager?.registerInputDeviceListener(listener, Handler(Looper.getMainLooper()))
        onDispose {
            inputManager?.unregisterInputDeviceListener(listener)
        }
    }

    // Clear held buttons whenever the screen pauses or is disabled, or another window gets the
    // controller (the notification shade, a dialog): Android then lets go of its keys, but a stick
    // stays where it was last seen, and nothing says when it's back in the middle.
    LaunchedEffect(active, windowFocused) {
        if (!active || !windowFocused) {
            val hadInput = !tracker.snapshot.isNeutral
            val cleared = tracker.reset()
            if (latestTrackSnapshot) snapshot = cleared
            if (hadInput) latestCallback(cleared, true, false)
        }
    }

    // Intercept controller keys and sticks at the Activity window before Compose focus or Back.
    DisposableEffect(host, active) {
        if (host == null || !active) return@DisposableEffect onDispose {}
        val handler = object : PhysicalGamepadEventHandler {
            private fun publish(result: PhysicalGamepadResult) {
                if (result.activeInput) {
                    val now = SystemClock.uptimeMillis()
                    // Keep-awake state only needs periodic refreshes, avoiding 120Hz recompositions.
                    if (lastActivityMs == 0L || now - lastActivityMs >= 1_000L) {
                        lastActivityMs = now
                    }
                    latestOnActive(now)
                }
                if (result.changed) {
                    if (latestTrackSnapshot) snapshot = result.snapshot
                    latestCallback(result.snapshot, result.urgent, result.activeInput)
                }
            }

            override fun onKeyEvent(event: KeyEvent): Boolean {
                val result = tracker.onKeyEvent(event)
                publish(result)
                return result.consumed
            }

            override fun onGenericMotionEvent(event: MotionEvent): Boolean {
                val result = tracker.onGenericMotionEvent(event)
                publish(result)
                return result.consumed
            }
        }
        host.registerGamepadHandler(token, handler)
        onDispose {
            host.unregisterGamepadHandler(token)
        }
    }

    val scope = rememberCoroutineScope()
    val tapBack: () -> Unit = remember(tracker, scope) {
        fun publish(next: PadSnapshot?) {
            if (next == null) return
            if (latestTrackSnapshot) snapshot = next
            latestCallback(next, true, true)
        }
        val tap: () -> Unit = {
            publish(tracker.setBack(true))
            scope.launch {
                delay(BACK_TAP_MS)
                publish(tracker.setBack(false))
            }
        }
        tap
    }

    return PhysicalGamepadBridgeState(
        connectedDevices = connected,
        snapshot = snapshot,
        lastActivityMs = lastActivityMs,
        tapBack = tapBack,
    )
}

/** How long the game sees Back held for a press that Android kept. */
private const val BACK_TAP_MS = 100L

/** A second Back within this time does what Back does on the screen. */
internal const val BACK_AGAIN_MS = 2_000L

/**
 * Back while a controller whose Back button is Android's ([ConnectedGamepad.backIsAndroids])
 * plays on the PC ([playing]). Android doesn't say which Back it was, the controller's or the
 * phone's: the first goes to the game, and a second within [BACK_AGAIN_MS] leaves. Goes after the
 * screen's own `BackHandler`, so that one is asked only then. With [alwaysTwice], Back needs the
 * second one with any controller and with none, where a swipe from the side is easily a mistake.
 */
@Composable
internal fun GamepadBackHandler(gamepad: PhysicalGamepadBridgeState, playing: Boolean, alwaysTwice: Boolean = false) {
    val context = LocalContext.current
    var again by remember { mutableStateOf(false) }
    LaunchedEffect(again) {
        if (!again) return@LaunchedEffect
        delay(BACK_AGAIN_MS)
        again = false
    }
    BackHandler(enabled = playing && (alwaysTwice || gamepad.backIsAndroids) && !again) {
        again = true
        if (gamepad.backIsAndroids) gamepad.tapBack()
        Toast.makeText(context, R.string.gamepad_back_again, Toast.LENGTH_SHORT).show()
    }
}

/** Keeps the phone's screen awake while a physical controller was used recently. */
@Composable
internal fun rememberPhysicalGamepadRecentlyActive(
    lastActivityMs: Long,
    timeoutMs: Long = app.nectarlink.android.ui.KEEP_AWAKE_AFTER_TOUCH_MS,
): Boolean {
    var recent by remember { mutableStateOf(false) }
    LaunchedEffect(lastActivityMs, timeoutMs) {
        if (lastActivityMs == 0L) {
            recent = false
            return@LaunchedEffect
        }
        recent = true
        delay(timeoutMs)
        recent = false
    }
    return recent
}
