// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.SystemClock
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import kotlin.math.abs
import kotlin.math.hypot

/** The Air mouse as it is now, for its pad and its Keep aiming switch. */
@Stable
internal class AirMouse(val hasGyro: Boolean) {
    /** A finger holds the pad. */
    var padHeld by mutableStateOf(false)

    /** Keep aiming is on. */
    var locked by mutableStateOf(false)

    /** Two fingers scroll, so the pointer holds still. */
    var paused by mutableStateOf(false)

    /** Where the dot on the pad is, from its middle. */
    var offset by mutableStateOf(Offset.Zero)

    val filter = AirMouseFilter()

    val aiming: Boolean get() = airMouseAiming(hasGyro = hasGyro, padHeld = padHeld, airLocked = locked, pausedForGesture = paused)
}

/** The Air mouse for [pcId]: while it aims, how the phone turns moves the PC's pointer. */
@Composable
internal fun rememberAirMouse(pcId: String, core: Core, sensitivity: Float, active: Boolean): AirMouse {
    val context = LocalContext.current
    val sensorManager = remember(context) { context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager }
    val gyro = remember(sensorManager) { sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE) }
    val air = remember(pcId, gyro) { AirMouse(hasGyro = gyro != null) }
    LaunchedEffect(active, air) {
        if (!active) {
            air.locked = false
            air.padHeld = false
            air.paused = false
        }
    }
    val currentSensitivity by rememberUpdatedState(sensitivity)
    val aiming = air.aiming
    val currentAiming by rememberUpdatedState(aiming)

    // Turn Keep aiming off if the user leaves the app or locks the phone so a
    // phone in a pocket or on a desk never drifts the PC pointer.
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner, air) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) {
                air.locked = false
                air.padHeld = false
                air.paused = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    DisposableEffect(aiming, air) {
        if (!aiming || gyro == null || sensorManager == null) {
            air.filter.reset()
            air.offset = Offset.Zero
            return@DisposableEffect onDispose {}
        }

        air.filter.reset()
        val listener = object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
                if (!currentAiming || event.sensor.type != Sensor.TYPE_GYROSCOPE || event.values.size < 3) return
                val (dx, dy) = air.filter.onSample(
                    wx = event.values[0],
                    wy = event.values[1],
                    wz = event.values[2],
                    timestampNs = event.timestamp,
                    sensitivity = currentSensitivity,
                )
                if (abs(dx) >= 0.05f || abs(dy) >= 0.05f) {
                    core.remoteMove(pcId, dx, dy)
                    val nextX = (air.offset.x + dx * 0.35f).coerceIn(-120f, 120f)
                    val nextY = (air.offset.y + dy * 0.35f).coerceIn(-120f, 120f)
                    air.offset = Offset(nextX, nextY)
                }
            }

            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
        }

        sensorManager.registerListener(listener, gyro, SensorManager.SENSOR_DELAY_GAME)
        onDispose {
            sensorManager.unregisterListener(listener)
            air.filter.reset()
            air.offset = Offset.Zero
        }
    }
    return air
}

/** The Air mouse's pad: held, it aims; a tap calls [onTap], also with a second finger; two fingers scroll. */
@Composable
internal fun AirMousePad(
    air: AirMouse,
    pcId: String,
    pcName: String,
    core: Core,
    hint: String,
    modifier: Modifier = Modifier,
    onTap: (secondFinger: Boolean) -> Unit,
) {
    val aiming = air.aiming
    val primaryColor = MaterialTheme.colorScheme.primary
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    val airDesc = stringResource(R.string.remote_mode_air)
    val currentOnTap by rememberUpdatedState(onTap)
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = if (aiming) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
        contentColor = if (aiming) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
        border = BorderStroke(
            width = if (aiming) 2.dp else 1.dp,
            color = if (aiming) primaryColor else outlineColor,
        ),
        modifier = modifier
            .semantics { contentDescription = airDesc }
            .pointerInput(pcId, air.hasGyro) {
                val tapSlop = viewConfiguration.touchSlop
                val tapTimeoutMs = 240L
                val toReference = TOUCHPAD_REFERENCE_DENSITY / density

                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    val downTime = SystemClock.uptimeMillis()
                    var maxPointers = 1
                    var totalMoved = 0f
                    // Two fingers dragging scroll, up and down or sideways (#442),
                    // like on the touchpad; the pointer holds still meanwhile.
                    var scrolled = false
                    var twoFingerMoved = 0f
                    var scrollAccumX = 0f
                    var scrollAccumY = 0f

                    if (!air.locked) {
                        air.filter.reset()
                        air.offset = Offset.Zero
                    }
                    air.paused = false
                    air.padHeld = air.hasGyro

                    while (true) {
                        val event = awaitPointerEvent()
                        val changes = event.changes
                        var pressedCount = 0
                        var sumDx = 0f
                        var sumDy = 0f
                        for (i in 0 until changes.size) {
                            val c = changes[i]
                            if (c.pressed) {
                                pressedCount++
                                val d = c.positionChange()
                                totalMoved += hypot(d.x, d.y)
                                sumDx += d.x
                                sumDy += d.y
                            }
                        }
                        if (pressedCount == 0) break
                        if (pressedCount > maxPointers) maxPointers = pressedCount
                        // Aim with one finger only: a second one stills the pointer,
                        // even when Keep aiming is on.
                        air.paused = pressedCount >= 2 || scrolled
                        air.padHeld = air.hasGyro && pressedCount == 1 && !scrolled
                        // Aiming owns horizontal motion too, even inside the Desk pager.
                        if (air.padHeld && sumDx != 0f) {
                            for (i in changes.indices) if (changes[i].pressed) changes[i].consume()
                        }

                        if (pressedCount >= 2) {
                            val avgDx = sumDx / pressedCount
                            val avgDy = sumDy / pressedCount
                            twoFingerMoved += hypot(avgDx, avgDy)
                            if (!scrolled && twoFingerMoved > tapSlop) scrolled = true
                            if (scrolled) {
                                scrollAccumX += avgDx * toReference
                                scrollAccumY += avgDy * toReference
                                if (abs(scrollAccumX) >= 18f || abs(scrollAccumY) >= 18f) {
                                    core.remoteScroll(pcId, -(scrollAccumX / 48f), -(scrollAccumY / 36f), fast = true)
                                    scrollAccumX = 0f
                                    scrollAccumY = 0f
                                }
                            }
                            for (i in 0 until changes.size) changes[i].consume()
                        }
                    }

                    air.padHeld = false
                    air.paused = false
                    if (!air.locked) {
                        air.filter.reset()
                        air.offset = Offset.Zero
                    }

                    val elapsed = SystemClock.uptimeMillis() - downTime
                    if (!scrolled && elapsed <= tapTimeoutMs && totalMoved <= tapSlop * 1.5f) {
                        if (maxPointers == 1) {
                            currentOnTap(false)
                        } else if (maxPointers == 2) {
                            currentOnTap(true)
                        }
                    }
                }
            },
    ) {
        Box(Modifier.fillMaxSize()) {
            Canvas(Modifier.fillMaxSize()) {
                val center = Offset(size.width / 2f, size.height / 2f)
                val ringColor = if (aiming) primaryColor.copy(alpha = 0.35f) else outlineColor.copy(alpha = 0.5f)
                drawCircle(
                    color = ringColor,
                    radius = 44.dp.toPx(),
                    center = center,
                )
                // Kept 24 dp from the edges, or at the centre while the pad is
                // narrower than that (a first layout pass, split screen): an
                // empty range would throw while drawing (#1244).
                val edge = 24.dp.toPx()
                val dotCenter = Offset(
                    x = clampToInset(center.x + air.offset.x.dp.toPx() * 0.4f, edge, size.width),
                    y = clampToInset(center.y + air.offset.y.dp.toPx() * 0.4f, edge, size.height),
                )
                drawCircle(
                    color = if (aiming) primaryColor else primaryColor.copy(alpha = 0.45f),
                    radius = if (aiming) 10.dp.toPx() else 6.dp.toPx(),
                    center = dotCenter,
                )
            }

            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(horizontal = 20.dp, vertical = 18.dp),
            ) {
                Text(
                    text = if (!air.hasGyro) {
                        stringResource(R.string.remote_air_no_gyro_title)
                    } else if (aiming) {
                        stringResource(R.string.remote_air_active, pcName)
                    } else {
                        stringResource(R.string.remote_air_hold, pcName)
                    },
                    style = MaterialTheme.typography.titleMedium,
                    textAlign = TextAlign.Center,
                )
            }

            Text(
                hint,
                style = MaterialTheme.typography.bodySmall,
                color = if (aiming) {
                    MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f)
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
                textAlign = TextAlign.Center,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(horizontal = 20.dp, vertical = 14.dp),
            )
        }
    }
}

/** Aims without holding the pad: a switch right above the buttons, so one hand can aim and click. */
@Composable
internal fun KeepAimingCard(air: AirMouse, modifier: Modifier = Modifier) {
    val primaryColor = MaterialTheme.colorScheme.primary
    val outlineColor = MaterialTheme.colorScheme.outlineVariant
    Surface(
        shape = MaterialTheme.shapes.large,
        color = if (air.locked) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
        contentColor = if (air.locked) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
        border = BorderStroke(
            width = 1.dp,
            color = if (air.locked) primaryColor else outlineColor,
        ),
        modifier = modifier
            .fillMaxWidth()
            .toggleable(
                value = air.locked,
                enabled = air.hasGyro,
                role = Role.Switch,
                onValueChange = { air.locked = it },
            ),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 10.dp),
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = stringResource(R.string.remote_air_keep_aiming),
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = stringResource(R.string.remote_air_keep_aiming_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = if (air.locked) {
                        MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f)
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Switch(
                checked = air.locked,
                onCheckedChange = null,
                enabled = air.hasGyro,
            )
        }
    }
}

/**
 * [value] kept at least [inset] inside 0..[extent]; the middle of [extent]
 * when it's too small for that inset on both sides.
 */
internal fun clampToInset(value: Float, inset: Float, extent: Float): Float =
    if (extent <= 2 * inset) extent / 2f else value.coerceIn(inset, extent - inset)
