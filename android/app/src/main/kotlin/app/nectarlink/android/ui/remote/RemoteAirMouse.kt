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
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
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
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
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
import app.nectarlink.android.ui.kit.FilledTonalButton
import kotlin.math.abs
import kotlin.math.hypot

@Composable
internal fun AirMouseView(
    pcId: String,
    pcName: String,
    core: Core,
    sensitivity: Float,
    utteranceJoiner: UtteranceJoiner,
    onStatus: (Core.RemoteAccess) -> Unit,
    pageActive: Boolean = true,
    onBusyChange: (Boolean) -> Unit = {},
    onSwipeLockChange: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val sensorManager = remember(context) {
        context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
    }
    val gyroSensor = remember(sensorManager) {
        sensorManager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
    }
    val hasGyro = gyroSensor != null

    var padHeld by remember { mutableStateOf(false) }
    var airLocked by remember(pcId) { mutableStateOf(false) }
    var pausedForGesture by remember { mutableStateOf(false) }
    var dictating by remember { mutableStateOf(false) }
    LaunchedEffect(pageActive) {
        if (!pageActive) {
            airLocked = false
            padHeld = false
            pausedForGesture = false
        }
    }
    LaunchedEffect(padHeld, airLocked, dictating) { onBusyChange(padHeld || airLocked || dictating) }
    LaunchedEffect(padHeld) { onSwipeLockChange(padHeld) }
    DisposableEffect(Unit) {
        onDispose {
            onBusyChange(false)
            onSwipeLockChange(false)
        }
    }
    var aimOffset by remember { mutableStateOf(Offset.Zero) }
    val filter = remember { AirMouseFilter() }
    val currentSensitivity by rememberUpdatedState(sensitivity)
    val currentAirLocked by rememberUpdatedState(airLocked)
    val aiming = airMouseAiming(
        hasGyro = hasGyro,
        padHeld = padHeld,
        airLocked = airLocked,
        pausedForGesture = pausedForGesture,
    )
    val currentAiming by rememberUpdatedState(aiming)

    // Turn Keep aiming off if the user leaves the app or locks the phone so a
    // phone in a pocket or on a desk never drifts the PC pointer.
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) {
                airLocked = false
                padHeld = false
                pausedForGesture = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    DisposableEffect(aiming, pcId, hasGyro) {
        if (!aiming || gyroSensor == null || sensorManager == null) {
            filter.reset()
            aimOffset = Offset.Zero
            return@DisposableEffect onDispose {}
        }

        filter.reset()
        val listener = object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
                if (!currentAiming || event.sensor.type != Sensor.TYPE_GYROSCOPE || event.values.size < 3) return
                val (dx, dy) = filter.onSample(
                    wx = event.values[0],
                    wy = event.values[1],
                    wz = event.values[2],
                    timestampNs = event.timestamp,
                    sensitivity = currentSensitivity,
                )
                if (abs(dx) >= 0.05f || abs(dy) >= 0.05f) {
                    core.remoteMove(pcId, dx, dy)
                    val nextX = (aimOffset.x + dx * 0.35f).coerceIn(-120f, 120f)
                    val nextY = (aimOffset.y + dy * 0.35f).coerceIn(-120f, 120f)
                    aimOffset = Offset(nextX, nextY)
                }
            }

            override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
        }

        sensorManager.registerListener(listener, gyroSensor, SensorManager.SENSOR_DELAY_GAME)
        onDispose {
            sensorManager.unregisterListener(listener)
            filter.reset()
            aimOffset = Offset.Zero
        }
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (!hasGyro) {
            StatusBanner(
                title = stringResource(R.string.remote_air_no_gyro_title),
                text = stringResource(R.string.remote_air_no_gyro_text),
            )
        }

        val primaryColor = MaterialTheme.colorScheme.primary
        val outlineColor = MaterialTheme.colorScheme.outlineVariant
        val airDesc = stringResource(R.string.remote_mode_air)
        Row(
            modifier = Modifier.weight(1f).fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = if (aiming) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = if (aiming) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
                border = BorderStroke(
                    width = if (aiming) 2.dp else 1.dp,
                    color = if (aiming) primaryColor else outlineColor,
                ),
                modifier = Modifier
                    .weight(1f)
                    .semantics { contentDescription = airDesc }
                    .pointerInput(pcId, hasGyro) {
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

                            if (!currentAirLocked) {
                                filter.reset()
                                aimOffset = Offset.Zero
                            }
                            pausedForGesture = false
                            padHeld = hasGyro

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
                                pausedForGesture = pressedCount >= 2 || scrolled
                                padHeld = hasGyro && pressedCount == 1 && !scrolled
                                // Aiming owns horizontal motion too, even inside the Desk pager.
                                if (padHeld && sumDx != 0f) {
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

                            padHeld = false
                            pausedForGesture = false
                            if (!currentAirLocked) {
                                filter.reset()
                                aimOffset = Offset.Zero
                            }

                            val elapsed = SystemClock.uptimeMillis() - downTime
                            if (!scrolled && elapsed <= tapTimeoutMs && totalMoved <= tapSlop * 1.5f) {
                                if (maxPointers == 1) {
                                    core.remoteButton(pcId, "left", "click", onStatus)
                                } else if (maxPointers == 2) {
                                    core.remoteButton(pcId, "right", "click", onStatus)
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
                            x = clampToInset(center.x + aimOffset.x.dp.toPx() * 0.4f, edge, size.width),
                            y = clampToInset(center.y + aimOffset.y.dp.toPx() * 0.4f, edge, size.height),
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
                            text = if (!hasGyro) {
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
                        stringResource(R.string.remote_air_hint),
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

            ScrollWheelStrip(
                pcId = pcId,
                core = core,
                modifier = Modifier.fillMaxHeight().width(34.dp),
            )
        }

        // Hands-free toggle right above Left / Right so one hand can aim and click.
        Surface(
            shape = MaterialTheme.shapes.large,
            color = if (airLocked) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
            contentColor = if (airLocked) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
            border = BorderStroke(
                width = 1.dp,
                color = if (airLocked) primaryColor else outlineColor,
            ),
            modifier = Modifier
                .fillMaxWidth()
                .toggleable(
                    value = airLocked,
                    enabled = hasGyro,
                    role = Role.Switch,
                    onValueChange = { airLocked = it },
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
                        color = if (airLocked) {
                            MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f)
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Switch(
                    checked = airLocked,
                    onCheckedChange = null,
                    enabled = hasGyro,
                )
            }
        }
        // Left / Right click buttons under the air mouse pad, left to right in every language
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.Absolute.spacedBy(8.dp),
        ) {
            FilledTonalButton(
                onClick = { core.remoteButton(pcId, "left", "click", onStatus) },
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                modifier = Modifier.weight(1f).height(48.dp),
            ) {
                Text(stringResource(R.string.remote_left_click), maxLines = 1)
            }
            FilledTonalButton(
                onClick = { core.remoteButton(pcId, "right", "click", onStatus) },
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                modifier = Modifier.weight(1f).height(48.dp),
            ) {
                Text(stringResource(R.string.remote_right_click), maxLines = 1)
            }
        }

        // Voice typing bar (Dictate button: hold to talk, or tap to start/stop)
        VoiceTypingBar(
            pcId = pcId,
            pcName = pcName,
            core = core,
            utteranceJoiner = utteranceJoiner,
            onStatus = onStatus,
            onActiveChange = { dictating = it },
        )
    }
}

/**
 * [value] kept at least [inset] inside 0..[extent]; the middle of [extent]
 * when it's too small for that inset on both sides.
 */
internal fun clampToInset(value: Float, inset: Float, extent: Float): Float =
    if (extent <= 2 * inset) extent / 2f else value.coerceIn(inset, extent - inset)
