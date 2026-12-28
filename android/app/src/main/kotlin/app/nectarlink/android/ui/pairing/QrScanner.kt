// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.pairing

import android.Manifest
import android.content.pm.PackageManager
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import app.nectarlink.android.ui.kit.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.camera.CameraTrouble
import app.nectarlink.android.camera.WithFreeCamera
import app.nectarlink.android.camera.watchCamera
import app.nectarlink.android.ui.detached
import app.nectarlink.android.ui.rememberPermissionRequest
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** Pairing links start with this; anything else is ignored while scanning. */
private const val LINK_PREFIX = "nectarlink://pair?"

/**
 * A camera preview that reports the first QR code [accepts] takes: a NectarLink pairing
 * link, unless told otherwise. Asks for the camera permission if needed.
 */
@Composable
fun QrScanner(
    onLink: (String) -> Unit,
    modifier: Modifier = Modifier,
    accepts: (String) -> Boolean = { it.startsWith(LINK_PREFIX) },
) {
    val context = LocalContext.current
    var granted by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED,
        )
    }
    val request = rememberPermissionRequest { granted = it[Manifest.permission.CAMERA] == true }
    LaunchedEffect(Unit) { if (!granted) request.askQuietly(Manifest.permission.CAMERA) }
    // Allowed in Android's settings, which Allow camera opens once Android stopped asking.
    LifecycleResumeEffect(Unit) {
        granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
        onPauseOrDispose {}
    }

    if (granted) {
        WithFreeCamera(modifier) { CameraPreview(onLink, accepts, modifier) }
    } else {
        Column(
            modifier = modifier
                .verticalScroll(rememberScrollState())
                .padding(24.dp),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(
                stringResource(R.string.camera_permission_needed),
                style = MaterialTheme.typography.bodyMedium,
                textAlign = TextAlign.Center,
            )
            Button(onClick = { request.ask(Manifest.permission.CAMERA) }, modifier = Modifier.padding(top = 12.dp)) {
                Text(stringResource(R.string.action_allow_camera))
            }
        }
    }
}

@Composable
private fun CameraPreview(onLink: (String) -> Unit, accepts: (String) -> Boolean, modifier: Modifier) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val currentOnLink by rememberUpdatedState(onLink)
    val currentAccepts by rememberUpdatedState(accepts)
    val previewView = remember { PreviewView(context).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }

    var failed by remember { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    DisposableEffect(lifecycleOwner, attempt) {
        val analyzerExecutor = Executors.newSingleThreadExecutor()
        val planeBuffer = PlaneBuffer()
        val found = AtomicBoolean(false)
        val disposed = AtomicBoolean(false)
        var boundProvider: ProcessCameraProvider? = null
        var boundPreview: Preview? = null
        var boundAnalysis: ImageAnalysis? = null
        var stopWatching: () -> Unit = {}
        val providerFuture = ProcessCameraProvider.getInstance(context)
        providerFuture.addListener({
            if (disposed.get()) return@addListener
            val provider = runCatching { providerFuture.get() }.getOrNull()
            if (provider == null) {
                failed = true
                return@addListener
            }
            if (disposed.get()) return@addListener
            val preview = Preview.Builder().build().also { it.surfaceProvider = previewView.surfaceProvider }
            val analysis = ImageAnalysis.Builder()
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .build()
            val reader = MultiFormatReader().apply {
                setHints(mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE)))
            }
            analysis.setAnalyzer(analyzerExecutor) { image ->
                image.use {
                    if (disposed.get() || found.get()) return@use
                    val text = decode(reader, planeBuffer, it)
                    if (text != null && currentAccepts(text) && !disposed.get() && found.compareAndSet(false, true)) {
                        ContextCompat.getMainExecutor(context).execute {
                            if (!disposed.get()) currentOnLink(text)
                        }
                    }
                }
            }
            val bound = runCatching {
                provider.bindToLifecycle(lifecycleOwner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
            }.recoverCatching {
                provider.bindToLifecycle(lifecycleOwner, CameraSelector.DEFAULT_FRONT_CAMERA, preview, analysis)
            }
            failed = bound.isFailure
            if (bound.isSuccess) {
                boundProvider = provider
                boundPreview = preview
                boundAnalysis = analysis
                stopWatching = bound.getOrThrow().watchCamera(lifecycleOwner) { failed = !it }
            } else {
                analysis.clearAnalyzer()
                android.util.Log.w("QrScanner", "couldn't bind camera for QR scanning", bound.exceptionOrNull())
            }
        }, ContextCompat.getMainExecutor(context))

        onDispose {
            disposed.set(true)
            stopWatching()
            boundAnalysis?.clearAnalyzer()
            val provider = boundProvider
            val preview = boundPreview
            val analysis = boundAnalysis
            if (provider != null && preview != null && analysis != null) {
                runCatching { provider.unbind(preview, analysis) }
            }
            analyzerExecutor.shutdown()
        }
    }

    Box(modifier, contentAlignment = Alignment.Center) {
        AndroidView(factory = { previewView.detached() }, modifier = Modifier.fillMaxSize())
        if (failed) {
            CameraTrouble(
                text = stringResource(R.string.pair_camera_failed),
                action = stringResource(R.string.action_try_again),
                onAction = { attempt++ },
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

/** Reusable byte array for copying CameraX Y-plane buffers on a single analyzer thread. */
internal class PlaneBuffer {
    private var bytes = ByteArray(0)

    fun copyFrom(buffer: ByteBuffer): ByteArray {
        val length = buffer.remaining()
        if (bytes.size < length) {
            bytes = ByteArray(length)
        }
        buffer.get(bytes, 0, length)
        return bytes
    }
}

/** Decodes a QR code from the frame's luminance (Y) plane, or null. */
private fun decode(reader: MultiFormatReader, planeBuffer: PlaneBuffer, image: ImageProxy): String? {
    val plane = image.planes[0]
    return decodeLuminance(
        reader = reader,
        planeBuffer = planeBuffer,
        buffer = plane.buffer,
        width = image.width,
        height = image.height,
        rowStride = plane.rowStride,
    )
}

/** Decodes a QR code from a Y-plane [buffer] using [planeBuffer], respecting [rowStride]. */
internal fun decodeLuminance(
    reader: MultiFormatReader,
    planeBuffer: PlaneBuffer,
    buffer: ByteBuffer,
    width: Int,
    height: Int,
    rowStride: Int,
): String? {
    if (width <= 0 || height <= 0 || rowStride < width) return null
    val length = buffer.remaining()
    val required = (height - 1).toLong() * rowStride + width
    if (length < required) return null
    val data = planeBuffer.copyFrom(buffer)
    val source = PlanarYUVLuminanceSource(
        data, rowStride, height, 0, 0, width, height, false,
    )
    return try {
        reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
    } catch (_: NotFoundException) {
        null
    } catch (_: Exception) {
        // A damaged or unusual code can make ZXing throw something else; this frame
        // just has no code, rather than the analyzer thread (and the app) going down.
        null
    } finally {
        reader.reset()
    }
}
