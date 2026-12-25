// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.core.PenContact
import app.nectarlink.core.PenSample
import app.nectarlink.core.PenTool
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin

/** Pure stylus math for the PC viewer's pen ([penInput]), shared with its unit tests. */
object PenMath {
    /**
     * The feature of a PC that takes a stylus as its pen tablet, derived from
     * the PC's `mirror.pen` capability.
     */
    const val FEATURE = "input.pen"

    /**
     * How long the pen may be out of range before the PC hears it went away.
     * Android reports a hover exit just before the tip touches down, so an
     * exit followed at once by a touch must not lift the pen on the PC.
     */
    const val AWAY_AFTER_EXIT_MS = 50L

    /**
     * How long after the tip lifts the pen counts as away unless it is seen
     * hovering: a lift straight out of range gets no hover exit at all.
     */
    const val AWAY_AFTER_LIFT_MS = 200L

    /** How long fingers stay ignored after the pen goes, for the palm resting beside it. */
    const val FINGERS_BLOCKED_MS = 500L

    /** How long the hover ring takes to fade as the tip touches or the pen goes. */
    const val RING_FADE_MS = 120

    /**
     * How long the pen's low latency ([holdLowLatencyWifi], unbuffered
     * input) outlasts the pen going away, for the pen coming back between
     * strokes.
     */
    const val LOW_LATENCY_LINGER_MS = 10_000L

    private const val MAX_TILT_DEGREES = 90f
    private const val DEGREES_PER_RADIAN = (180.0 / PI).toFloat()

    private const val PRIMARY: UByte = 1u
    private const val SECONDARY: UByte = 2u

    fun isPen(type: PointerType): Boolean = type == PointerType.Stylus || type == PointerType.Eraser

    /**
     * Android's [tilt] from upright and [orientation] of the pen (both in
     * radians, as `AXIS_TILT` and `AXIS_ORIENTATION`) as W3C `tiltX` and
     * `tiltY` in degrees: positive when the pen's top leans right, and
     * towards the user. The inverse of Android's own conversion (InputReader),
     * as Sunshine does it.
     */
    fun tiltDegrees(tilt: Float, orientation: Float): Pair<Float, Float> {
        if (!tilt.isFinite() || !orientation.isFinite() || tilt == 0f) return 0f to 0f
        val lean = sin(tilt)
        val upright = cos(tilt)
        val tiltX = atan2(-sin(orientation) * lean, upright) * DEGREES_PER_RADIAN
        val tiltY = atan2(cos(orientation) * lean, upright) * DEGREES_PER_RADIAN
        return tiltX.coerceIn(-MAX_TILT_DEGREES, MAX_TILT_DEGREES) to
            tiltY.coerceIn(-MAX_TILT_DEGREES, MAX_TILT_DEGREES)
    }

    /**
     * A `MotionEvent` button state as the protocol's side buttons. A pen's
     * barrel buttons come as the stylus buttons on most devices, as the
     * mouse's secondary and tertiary on some.
     */
    fun buttons(buttonState: Int): UByte {
        val primaryHeld = buttonState and (MotionEvent.BUTTON_STYLUS_PRIMARY or MotionEvent.BUTTON_SECONDARY) != 0
        val secondaryHeld = buttonState and (MotionEvent.BUTTON_STYLUS_SECONDARY or MotionEvent.BUTTON_TERTIARY) != 0
        var buttons: UByte = 0u
        if (primaryHeld) buttons = buttons or PRIMARY
        if (secondaryHeld) buttons = buttons or SECONDARY
        return buttons
    }

    /**
     * Whether the pen at [index] touches the screen in an event with
     * [actionMasked] (acting on pointer [actionIndex]), going by the event
     * itself: a pen in a touch stream touches, one in a hover stream doesn't,
     * and a side button pressed or let go changes nothing ([wasTouching]).
     */
    fun touching(actionMasked: Int, actionIndex: Int, index: Int, wasTouching: Boolean): Boolean =
        when (actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE, MotionEvent.ACTION_POINTER_DOWN -> true
            MotionEvent.ACTION_POINTER_UP -> actionIndex != index
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL,
            MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_HOVER_EXIT,
            -> false
            else -> wasTouching
        }

    /** A touching tip's pressure, 0 to 1; anything else presses with nothing. */
    fun pressure(raw: Float, touching: Boolean): Float =
        if (touching && raw.isFinite()) raw.coerceIn(0f, 1f) else 0f

    /** [pressure] (0 to 1) as the chosen [feel] has it: Soft reaches full pressure sooner, Firm later. */
    fun pressureFeel(pressure: Float, feel: PressureFeel): Float {
        val clamped = if (pressure.isFinite()) pressure.coerceIn(0f, 1f) else 0f
        return if (feel == PressureFeel.Normal) clamped else clamped.pow(feel.exponent).coerceIn(0f, 1f)
    }

    /**
     * [sample] as this phone's stylus settings send it: with the side button
     * as an eraser, a held button is the eraser end (and no button), and the
     * pressure follows the chosen feel. The pen's own eraser end is the eraser
     * whatever the setting.
     */
    fun withPrefs(sample: PenSample, prefs: StylusPrefs): PenSample {
        var adjusted = sample
        if (prefs.sideButton == StylusSideButton.Eraser && adjusted.buttons != NO_BUTTONS) {
            adjusted = adjusted.copy(tool = PenTool.ERASER, buttons = NO_BUTTONS)
        }
        if (adjusted.contact == PenContact.TOUCH && prefs.pressureFeel != PressureFeel.Normal) {
            adjusted = adjusted.copy(pressure = pressureFeel(adjusted.pressure, prefs.pressureFeel))
        }
        return adjusted
    }

    private const val NO_BUTTONS: UByte = 0u

    /** A line of the one-time hint the first time the pen comes near a PC that takes it. */
    enum class HintLine {
        /** Always: the pen draws with pressure. */
        Pressure,

        /** On a Windows PC: Krita needs Windows Ink for pressure. */
        Krita,

        /** On a phone with Samsung's Air command: it takes the side button first. */
        AirCommand,
    }

    /** The hint's lines for a PC whose system is [pcOs], on a phone that has Air command or not. */
    fun hintLines(pcOs: String, airCommand: Boolean): List<HintLine> = buildList {
        add(HintLine.Pressure)
        if (pcOs.equals("windows", ignoreCase = true)) add(HintLine.Krita)
        if (airCommand) add(HintLine.AirCommand)
    }

    private const val MICROS_PER_MILLI = 1_000L
    private const val NANOS_PER_MICRO = 1_000L

    /**
     * A sample's time for the PC, in microseconds of `SystemClock.uptimeMillis()`'s
     * clock, which `MotionEvent` times count on: from [nanos] when Android gives
     * them (14 and later), else [millis].
     */
    fun timeUs(nanos: Long?, millis: Long): ULong =
        (nanos?.let { it / NANOS_PER_MICRO } ?: (millis * MICROS_PER_MILLI)).coerceAtLeast(0L).toULong()

    /** [sample] lifted off the screen: a stroke begun off the PC's picture draws nothing. */
    fun hovering(sample: PenSample): PenSample =
        if (sample.contact == PenContact.TOUCH) sample.copy(contact = PenContact.HOVER, pressure = 0f) else sample

    /**
     * What a phone with a stylus sends the PC once it shows the PC's screen,
     * at [now] (`SystemClock.uptimeMillis()`): a pen away, which tells the PC
     * to ready its pen tablet before the first stroke.
     */
    fun hello(now: Long): PenSample = PenSample(
        x = 0.5f,
        y = 0.5f,
        contact = PenContact.AWAY,
        tool = PenTool.PEN,
        pressure = 0f,
        tiltX = 0f,
        tiltY = 0f,
        buttons = 0u,
        timeUs = timeUs(nanos = null, millis = now),
    )
}

/** Whether this phone has a stylus: its own, or one paired over Bluetooth. */
internal fun hasStylus(): Boolean = InputDevice.getDeviceIds().any { id ->
    InputDevice.getDevice(id)?.supportsSource(InputDevice.SOURCE_STYLUS) == true
}

/** Samsung's S Pen system feature, on phones and tablets whose pen has Air command. */
private const val SPEN_FEATURE = "com.sec.feature.spen_usp"

/** Samsung's Air command, which opens on the side button (listed in the manifest's queries). */
private const val AIR_COMMAND_PACKAGE = "com.samsung.android.service.aircommand"

/**
 * Whether Samsung's Air command is on this phone, which takes the pen's side
 * button for itself: going by the S Pen feature or the Air command app being
 * there, never by the phone's maker or model.
 */
internal fun hasAirCommand(context: Context): Boolean {
    val packages = context.packageManager
    if (packages.hasSystemFeature(SPEN_FEATURE)) return true
    return runCatching { packages.getPackageInfo(AIR_COMMAND_PACKAGE, 0) }.isSuccess
}

/**
 * Whether the stylus is near the screen, and for how long fingers stay
 * ignored: shared by the pen's handler and the finger gestures. Times are
 * `SystemClock.uptimeMillis()`.
 */
class PenTracker {
    /** The newest sample sent while the pen was near; null once it went away. */
    var last: PenSample? = null
        private set

    private var awayDueAt: Long? = null
    private var leftAt: Long? = null

    val near: Boolean get() = last != null

    /** The pen was seen at [sample]: any pending away is called off. */
    fun moved(sample: PenSample) {
        last = if (sample.contact == PenContact.AWAY) null else sample
        awayDueAt = null
    }

    /** The pen left range or lifted at [now]: it counts as away after [graceMs] unless seen again. */
    fun leaving(now: Long, graceMs: Long) {
        if (near) awayDueAt = now + graceMs
    }

    /** How long until a pending away is due, or null when none is. */
    fun millisUntilAway(now: Long): Long? = awayDueAt?.let { (it - now).coerceAtLeast(0L) }

    /**
     * The pen went away at [now] (`SystemClock.uptimeMillis()`): the sample
     * that tells the PC, or null when it wasn't near.
     */
    fun away(now: Long): PenSample? {
        val sample = last ?: return null
        last = null
        awayDueAt = null
        leftAt = now
        val time = maxOf(sample.timeUs, PenMath.timeUs(nanos = null, millis = now))
        return sample.copy(contact = PenContact.AWAY, pressure = 0f, buttons = 0u, timeUs = time)
    }

    /** Whether a finger touching at [now] is the palm under the pen, not a gesture. */
    fun blocksFingers(now: Long): Boolean {
        if (near) return true
        val left = leftAt ?: return false
        return now - left < PenMath.FINGERS_BLOCKED_MS
    }
}

/**
 * Takes the stylus over this view to [send] as the PC's pen, before any
 * finger gesture sees it: every sample the screen batched, with its pressure,
 * tilt and buttons. Fingers are left alone; the finger gestures ask [pen]
 * whether to ignore them.
 *
 * [aspect] and [zoom] place the pen on the PC's screen; while [canSend] is
 * false the pen is not passed on, and a pen near is sent away. A stroke begun
 * off the picture (on the bars beside it) only hovers, at the picture's edge.
 * [adjust] applies this phone's stylus settings to each sample before it's
 * sent ([PenMath.withPrefs]). [onNear] hears whether the pen is near after
 * each event, and [onSample] the newest sample sent while it's near (null once
 * it's away), for the hover ring.
 */
internal suspend fun PointerInputScope.penInput(
    pen: PenTracker,
    aspect: () -> Float,
    zoom: () -> PcZoom,
    canSend: () -> Boolean,
    zoomSpills: () -> Boolean = { false },
    adjust: (PenSample) -> PenSample,
    send: (List<PenSample>) -> Unit,
    onNear: (Boolean) -> Unit,
    onSample: (PenSample?) -> Unit,
) {
    awaitPointerEventScope {
        // Whether the tip touches the phone's screen, wherever it is.
        var tipDown = false
        var strokeOffPicture = false
        while (true) {
            // The pen may have been sent away from outside (input stopped).
            if (!pen.near) tipDown = false
            val awayIn = pen.millisUntilAway(SystemClock.uptimeMillis())
            val event = when {
                awayIn == 0L -> null
                awayIn != null -> withTimeoutOrNull(awayIn) { awaitPointerEvent(PointerEventPass.Initial) }
                else -> awaitPointerEvent(PointerEventPass.Initial)
            }
            if (event == null) {
                pen.away(SystemClock.uptimeMillis())?.let { send(listOf(it)) }
                tipDown = false
                onNear(pen.near)
                onSample(pen.last)
                continue
            }
            val change = event.changes.firstOrNull { PenMath.isPen(it.type) } ?: continue
            event.changes.forEach { if (PenMath.isPen(it.type)) it.consume() }

            val now = SystemClock.uptimeMillis()
            if (!canSend()) {
                pen.away(now)?.let { send(listOf(it)) }
                tipDown = false
                onNear(pen.near)
                onSample(pen.last)
                continue
            }
            val cw = size.width.toFloat()
            val ch = size.height.toFloat()
            val viewport = PcMirrorMath.computeVideoViewport(cw, ch, aspect())
            val currentZoom = zoom()
            val bounds = PcMirrorMath.zoomBounds(cw, ch, viewport, zoomSpills())
            // What of the picture is in view: its frame, or zoomed in full screen, what it covers.
            val shown = PcMirrorMath.shownRect(viewport, currentZoom, bounds)
            fun place(at: Offset): Pair<Float, Float> {
                // Off the picture in view, the pen is at its edge.
                val inFrame = Offset(
                    at.x.coerceIn(shown.left, shown.right),
                    at.y.coerceIn(shown.top, shown.bottom),
                )
                val (x, y) = PcMirrorMath.unzoom(inFrame.x, inFrame.y, viewport, currentZoom)
                return PcMirrorMath.mapTouchToNormalized(x, y, viewport, clampOutside = true) ?: (0.5f to 0.5f)
            }

            val exited = event.type == PointerEventType.Exit ||
                event.motionEvent?.actionMasked == MotionEvent.ACTION_HOVER_EXIT
            if (exited) {
                pen.leaving(now, PenMath.AWAY_AFTER_EXIT_MS)
                continue
            }
            val samples = penSamples(event, change, pen.last, tipDown, ::place)
            val touching = samples.last().contact == PenContact.TOUCH
            if (touching && !tipDown) {
                strokeOffPicture = !shown.contains(change.position.x, change.position.y)
            }
            val lifted = tipDown && !touching
            tipDown = touching
            val placed = if (touching && strokeOffPicture) samples.map(PenMath::hovering) else samples
            val sent = placed.map(adjust)
            pen.moved(sent.last())
            send(sent)
            if (lifted) pen.leaving(now, PenMath.AWAY_AFTER_LIFT_MS)
            onNear(pen.near)
            onSample(pen.last)
        }
    }
}

/**
 * The samples in [event] for the pen's [change], oldest first, placed on the
 * PC's screen by [place]. Reads the platform `MotionEvent` for what Compose
 * leaves out (the samples batched between frames, tilt, buttons), so it must
 * run before the handler awaits its next event. [tipDown] is whether the tip
 * touched before.
 */
private fun penSamples(
    event: PointerEvent,
    change: PointerInputChange,
    last: PenSample?,
    tipDown: Boolean,
    place: (Offset) -> Pair<Float, Float>,
): List<PenSample> {
    val tool = if (change.type == PointerType.Eraser) PenTool.ERASER else PenTool.PEN
    val motion = event.motionEvent
    val index = motion?.let(::penIndex)
    if (motion == null || index == null) {
        val touching = change.pressed
        val contact = if (touching) PenContact.TOUCH else PenContact.HOVER
        // A synthetic event: where Compose says the pen is, leaning as before.
        val (x, y) = place(change.position)
        return listOf(
            PenSample(
                x = x,
                y = y,
                contact = contact,
                tool = tool,
                pressure = PenMath.pressure(change.pressure, touching),
                tiltX = last?.tiltX ?: 0f,
                tiltY = last?.tiltY ?: 0f,
                buttons = last?.buttons ?: 0u,
                // Never before the sample sent last, which may count finer than milliseconds.
                timeUs = maxOf(PenMath.timeUs(nanos = null, millis = change.uptimeMillis), last?.timeUs ?: 0uL),
            ),
        )
    }
    val touching = PenMath.touching(
        motion.actionMasked,
        motion.actionIndex,
        index,
        wasTouching = tipDown,
    )
    val contact = if (touching) PenContact.TOUCH else PenContact.HOVER
    // The MotionEvent is in the window's coordinates; Compose's are this view's.
    val shift = change.position - Offset(motion.getX(index), motion.getY(index))
    val buttons = PenMath.buttons(motion.buttonState)
    fun sample(x: Float, y: Float, pressure: Float, tilt: Float, orientation: Float, timeUs: ULong): PenSample {
        val (onPcX, onPcY) = place(Offset(x, y) + shift)
        val (tiltX, tiltY) = PenMath.tiltDegrees(tilt, orientation)
        return PenSample(
            x = onPcX,
            y = onPcY,
            contact = contact,
            tool = tool,
            pressure = PenMath.pressure(pressure, touching),
            tiltX = tiltX,
            tiltY = tiltY,
            buttons = buttons,
            timeUs = timeUs,
        )
    }
    val samples = ArrayList<PenSample>(motion.historySize + 1)
    for (h in 0 until motion.historySize) {
        samples += sample(
            motion.getHistoricalX(index, h),
            motion.getHistoricalY(index, h),
            motion.getHistoricalPressure(index, h),
            motion.getHistoricalAxisValue(MotionEvent.AXIS_TILT, index, h),
            motion.getHistoricalAxisValue(MotionEvent.AXIS_ORIENTATION, index, h),
            PenMath.timeUs(
                nanos = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    motion.getHistoricalEventTimeNanos(h)
                } else {
                    null
                },
                millis = motion.getHistoricalEventTime(h),
            ),
        )
    }
    samples += sample(
        motion.getX(index),
        motion.getY(index),
        motion.getPressure(index),
        motion.getAxisValue(MotionEvent.AXIS_TILT, index),
        motion.getAxisValue(MotionEvent.AXIS_ORIENTATION, index),
        PenMath.timeUs(
            nanos = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) motion.eventTimeNanos else null,
            millis = motion.eventTime,
        ),
    )
    return samples
}

private fun penIndex(motion: MotionEvent): Int? =
    (0 until motion.pointerCount).firstOrNull {
        val toolType = motion.getToolType(it)
        toolType == MotionEvent.TOOL_TYPE_STYLUS || toolType == MotionEvent.TOOL_TYPE_ERASER
    }

/**
 * Whether a touch beginning with [first] at [now] belongs to the pen rather
 * than the finger gestures: the pen itself, when [penTaken] by the PC, or a
 * palm resting beside it.
 */
internal fun PenTracker.ownsTouch(first: PointerInputChange, penTaken: Boolean, now: Long): Boolean =
    (penTaken && PenMath.isPen(first.type)) || blocksFingers(now)

/**
 * Whether a touch of [type] at [now] on a control beside the picture is the
 * palm under the pen, to be ignored: anything but the pen itself, while the PC
 * takes the pen ([penTaken]) and it's near or just went.
 */
internal fun PenTracker.blocksControlTouch(type: PointerType, penTaken: Boolean, now: Long): Boolean =
    penTaken && !PenMath.isPen(type) && blocksFingers(now)

/**
 * Keeps Wi-Fi out of power saving while the pen draws on the PC: in power
 * saving the phone sends in bursts every tens of milliseconds, which the PC
 * then has to wait out. Low-latency mode (Android 10 and later) works only
 * while the app is in front with the screen on, as it is while drawing.
 * Release it once the pen is put down ([PenMath.LOW_LATENCY_LINGER_MS]).
 */
@Suppress("DEPRECATION")
internal fun holdLowLatencyWifi(context: Context): WifiManager.WifiLock? {
    val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        WifiManager.WIFI_MODE_FULL_LOW_LATENCY
    } else {
        WifiManager.WIFI_MODE_FULL_HIGH_PERF
    }
    val wifi = context.applicationContext.getSystemService(WifiManager::class.java) ?: return null
    return wifi.createWifiLock(mode, "nectarlink:pen").apply {
        setReferenceCounted(false)
        runCatching { acquire() }
    }
}

/**
 * The system's own pointer, hidden over the PC's picture while the pen draws:
 * the hover ring ([drawPenRing]) is the one mark under the tip.
 */
internal val HIDDEN_PEN_POINTER: PointerIcon = PointerIcon(android.view.PointerIcon.TYPE_NULL)

/**
 * Ignores fingers on the controls beside the picture while the pen is near,
 * and for a moment after ([PenTracker.blocksFingers]), when the PC takes it
 * ([penTaken]): a palm resting on them presses nothing. A tap with the pen
 * itself still works.
 */
internal fun Modifier.palmGuard(pen: PenTracker, penTaken: () -> Boolean): Modifier = pointerInput(pen) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val now = SystemClock.uptimeMillis()
            event.changes.forEach { if (pen.blocksControlTouch(it.type, penTaken(), now)) it.consume() }
        }
    }
}

/**
 * The pen's hover ring at [center]: a thin white ring with a dark halo, seen
 * on light and dark pictures alike, dashed for the eraser, at [alpha].
 */
internal fun DrawScope.drawPenRing(center: Offset, eraser: Boolean, alpha: Float) {
    if (alpha <= 0f) return
    val radius = 6.dp.toPx()
    val line = 1.5.dp.toPx()
    val dashes = if (eraser) PathEffect.dashPathEffect(floatArrayOf(2.5.dp.toPx(), 2.dp.toPx())) else null
    drawCircle(
        color = Color.Black.copy(alpha = 0.55f * alpha),
        radius = radius,
        center = center,
        style = Stroke(width = line + 2.dp.toPx(), pathEffect = dashes),
    )
    drawCircle(
        color = Color.White.copy(alpha = alpha),
        radius = radius,
        center = center,
        style = Stroke(width = line, pathEffect = dashes),
    )
}

/**
 * The one-time hint the first time the pen comes near a PC that takes it: what
 * the pen does, and on a Windows PC or a phone with Air command, the one step
 * that may be needed ([PenMath.hintLines]). Stays until **Got it**.
 */
@Composable
internal fun PenHint(
    visible: Boolean,
    lines: List<PenMath.HintLine>,
    reducedMotion: Boolean,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    AnimatedVisibility(
        visible = visible,
        enter = if (reducedMotion) {
            fadeIn(tween(PenMath.RING_FADE_MS))
        } else {
            fadeIn(tween(200)) + slideInVertically(tween(250)) { it / 4 }
        },
        exit = fadeOut(tween(if (reducedMotion) PenMath.RING_FADE_MS else 200)),
        modifier = modifier,
    ) {
        Surface(
            color = MaterialTheme.colorScheme.surfaceContainerHighest,
            contentColor = MaterialTheme.colorScheme.onSurface,
            shape = MaterialTheme.shapes.medium,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            shadowElevation = 6.dp,
            modifier = Modifier
                .widthIn(max = 420.dp)
                .fillMaxWidth()
                .semantics { liveRegion = LiveRegionMode.Polite },
        ) {
            Row(
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                modifier = Modifier.padding(start = 14.dp, top = 12.dp, end = 4.dp, bottom = 4.dp),
            ) {
                Column(Modifier.weight(1f).padding(bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    lines.forEachIndexed { index, line ->
                        Text(
                            text = stringResource(
                                when (line) {
                                    PenMath.HintLine.Pressure -> R.string.pc_mirror_pen_hint
                                    PenMath.HintLine.Krita -> R.string.pc_mirror_pen_hint_krita
                                    PenMath.HintLine.AirCommand -> R.string.pc_mirror_pen_hint_air_command
                                },
                            ),
                            style = MaterialTheme.typography.bodyMedium,
                            color = if (index == 0) {
                                MaterialTheme.colorScheme.onSurface
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                        )
                    }
                }
                TextButton(onClick = onDismiss) {
                    Text(stringResource(R.string.pc_mirror_pen_hint_ok))
                }
            }
        }
    }
}
