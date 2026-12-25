// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.core.batteryFrom
import app.nectarlink.core.Battery
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay

/** The safe insets, with room for the drift: clear of the camera hole and the rounded corners at full drift. */
@Composable
internal fun rememberDeskInsets(): DeskInsets {
    val cutout = WindowInsets.displayCutout.asPaddingValues()
    val direction = LocalLayoutDirection.current
    fun edge(cutoutSide: Dp): Dp = max(EDGE, if (cutoutSide > 0.dp) cutoutSide + DeskDrift.X_DP.dp + 4.dp else 0.dp)
    return DeskInsets(
        left = edge(cutout.calculateLeftPadding(direction)),
        top = edge(cutout.calculateTopPadding()),
        right = edge(cutout.calculateRightPadding(direction)),
        bottom = edge(cutout.calculateBottomPadding()),
    )
}

private val EDGE = 24.dp

@Immutable
internal data class DeskInsets(val left: Dp, val top: Dp, val right: Dp, val bottom: Dp)

/** The phone's own battery, kept up to date while Desk clock is shown (also with NectarLink's service off). */
@Composable
internal fun rememberPhoneBattery(): Battery? {
    val context = LocalContext.current
    var battery by remember { mutableStateOf<Battery?>(null) }
    DisposableEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                battery = batteryFrom(context, intent)
            }
        }
        // Sticky: registering also delivers the current state.
        val current = ContextCompat.registerReceiver(
            context,
            receiver,
            IntentFilter(Intent.ACTION_BATTERY_CHANGED),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        if (current != null) battery = batteryFrom(context, current)
        onDispose { runCatching { context.unregisterReceiver(receiver) } }
    }
    return battery
}

/**
 * Whether the room is dark, from the light sensor, while [enabled] and the screen is started; false without a sensor.
 * It starts from [lastDark], what it said before the clock was left for a moment.
 */
@Composable
internal fun rememberDarkRoom(enabled: Boolean, lastDark: Boolean): Boolean {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var reading by remember { mutableStateOf(lastDark) }
    var dark by remember { mutableStateOf(lastDark) }
    LaunchedEffect(enabled, lifecycle) {
        val manager = context.getSystemService(SensorManager::class.java)
        val sensor = manager?.getDefaultSensor(Sensor.TYPE_LIGHT)
        if (!enabled || manager == null || sensor == null) {
            reading = false
            return@LaunchedEffect
        }
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val listener = object : SensorEventListener {
                override fun onSensorChanged(event: SensorEvent) {
                    event.values.firstOrNull()?.let { reading = DeskNight.dark(reading, it) }
                }

                override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
            }
            manager.registerListener(listener, sensor, SensorManager.SENSOR_DELAY_NORMAL)
            try {
                awaitCancellation()
            } finally {
                manager.unregisterListener(listener)
            }
        }
    }
    // A change has to hold a moment, so a passing hand doesn't flip it.
    LaunchedEffect(reading) {
        if (reading != dark) {
            delay(DeskNight.SETTLE_MS)
            dark = reading
        }
    }
    return dark
}

/** Sets the window's brightness while shown: [value] from 0 to 1, or null for the system's own. */
@Composable
internal fun WindowBrightness(value: Float?) {
    val window = LocalActivity.current?.window
    DisposableEffect(window, value) {
        if (window == null) return@DisposableEffect onDispose {}
        val before = window.attributes.screenBrightness
        window.attributes = window.attributes.apply {
            screenBrightness = value ?: WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
        }
        onDispose {
            window.attributes = window.attributes.apply { screenBrightness = before }
        }
    }
}
