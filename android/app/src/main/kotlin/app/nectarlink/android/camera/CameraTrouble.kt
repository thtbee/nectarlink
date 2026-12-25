// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.camera

import androidx.camera.core.Camera
import androidx.camera.core.CameraState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.Observer
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.webcam.WebcamService

/** In place of a camera's picture: why there's none, and what to do about it. */
@Composable
internal fun CameraTrouble(
    text: String,
    action: String,
    onAction: () -> Unit,
    modifier: Modifier = Modifier,
    color: Color = LocalContentColor.current,
) {
    Column(
        modifier = modifier.verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(text, style = MaterialTheme.typography.bodyMedium, color = color, textAlign = TextAlign.Center)
        Button(onClick = onAction) { Text(action) }
    }
}

/**
 * [content] once the camera is free. While it streams to a PC as its webcam, another screen
 * taking it would freeze that picture without a word, so this asks to stop the webcam first.
 */
@Composable
internal fun WithFreeCamera(
    modifier: Modifier = Modifier,
    color: Color = LocalContentColor.current,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val webcam by WebcamService.session.collectAsStateWithLifecycle()
    if (webcam.active || webcam.connecting) {
        CameraTrouble(
            text = stringResource(R.string.camera_busy_webcam),
            action = stringResource(R.string.webcam_stop),
            onAction = { WebcamService.stop(context) },
            modifier = modifier,
            color = color,
        )
    } else {
        content()
    }
}

/**
 * Tells [onChange] whether the camera gives a picture: binding succeeds also while another
 * app has the camera, and only its state says so. Returns what ends the watching.
 */
internal fun Camera.watchCamera(owner: LifecycleOwner, onChange: (works: Boolean) -> Unit): () -> Unit {
    val state = cameraInfo.cameraState
    val observer = Observer<CameraState> { onChange(it.error == null) }
    state.observe(owner, observer)
    return { state.removeObserver(observer) }
}
