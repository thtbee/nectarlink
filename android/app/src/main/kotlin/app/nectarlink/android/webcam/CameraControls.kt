// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.webcam

import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.util.Log
import androidx.annotation.OptIn
import androidx.camera.camera2.interop.Camera2CameraControl
import androidx.camera.camera2.interop.Camera2CameraInfo
import androidx.camera.camera2.interop.CaptureRequestOptions
import androidx.camera.camera2.interop.ExperimentalCamera2Interop
import androidx.camera.core.Camera
import androidx.camera.core.FocusMeteringAction
import androidx.camera.core.Preview
import androidx.camera.core.SurfaceOrientedMeteringPointFactory
import app.nectarlink.core.WebcamControlFailure
import app.nectarlink.core.WebcamControlRequest
import app.nectarlink.core.WebcamControlState
import app.nectarlink.core.WebcamControlsInfo
import app.nectarlink.core.WebcamExposureCaps
import app.nectarlink.core.WebcamFocus
import app.nectarlink.core.WebcamFocusCaps
import app.nectarlink.core.WebcamWhiteBalanceCaps
import com.google.common.util.concurrent.ListenableFuture
import java.util.concurrent.TimeUnit

/**
 * What the camera bound for the webcam can do about focus, exposure and
 * white balance, and changing it for a PC (`webcam.control`,
 * `docs/protocol/webcam.md` §5). One per binding: a camera that is bound
 * again (the other camera, another size) starts at its own settings, as the
 * protocol says, and the PC is told what this one can do.
 *
 * Every call is on the main thread, as CameraX's are. Focus and exposure
 * compensation go through CameraX; locking focus, exposure or white balance,
 * manual focus and the white balance presets are Camera2 request options,
 * which [push] sends all at once so that one left out of a request stays as
 * it was.
 */
@OptIn(ExperimentalCamera2Interop::class)
internal class CameraControls(private val camera: Camera, private val preview: Preview) {
    private val cameraInfo = camera.cameraInfo
    private val characteristics = Camera2CameraInfo.from(cameraInfo)

    private fun <T> characteristic(key: CameraCharacteristics.Key<T>): T? =
        runCatching { characteristics.getCameraCharacteristic(key) }.getOrNull()

    /** The nearest the lens focuses, in diopters; 0 for a camera whose focus is fixed. */
    private val nearestDiopters = characteristic(CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE) ?: 0f
    private val afModes = characteristic(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES) ?: IntArray(0)
    private val aeLockAvailable = characteristic(CameraCharacteristics.CONTROL_AE_LOCK_AVAILABLE) == true
    private val awbLockAvailable = characteristic(CameraCharacteristics.CONTROL_AWB_LOCK_AVAILABLE) == true
    private val awbModes = characteristic(CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES) ?: IntArray(0)

    /** Hundredths of a stop of one exposure step; 0 when the camera can't compensate. */
    private val exposureStep: Int = cameraInfo.exposureState.let {
        if (it.isExposureCompensationSupported) {
            WebcamControlMap.stepHundredths(it.exposureCompensationStep.numerator, it.exposureCompensationStep.denominator)
        } else {
            0
        }
    }

    private val focusModes: List<String> = buildList {
        val focusable = nearestDiopters > 0f
        if (focusable) add(WebcamControlMap.FOCUS_CONTINUOUS)
        if (runCatching { cameraInfo.isFocusMeteringSupported(pointAction(0.5f, 0.5f, hold = false)) }.getOrDefault(false)) {
            add(WebcamControlMap.FOCUS_POINT)
        }
        if (focusable && CameraMetadata.CONTROL_AF_MODE_AUTO in afModes) add(WebcamControlMap.FOCUS_LOCKED)
        if (focusable && CameraMetadata.CONTROL_AF_MODE_OFF in afModes) add(WebcamControlMap.FOCUS_MANUAL)
    }
    private val whiteBalanceModes = WebcamControlMap.whiteBalanceModes(awbModes, awbLockAvailable)

    private var focusState = WebcamControlMap.FOCUS_CONTINUOUS

    /** The AF mode set by hand (locked or manual); a focus CameraX holds itself has none. */
    private var afOption: Int? = null
    private var focusDistance: Int? = null
    private var aeLocked = false
    private var whiteBalanceState = WebcamControlMap.WB_AUTO

    /** What this camera can do, and where its controls are. */
    fun info(): WebcamControlsInfo {
        val exposure = cameraInfo.exposureState
        return WebcamControlsInfo(
            focus = focusModes.takeIf { it.isNotEmpty() }?.let { WebcamFocusCaps(it) },
            exposure = if (exposureStep > 0 || aeLockAvailable) {
                WebcamExposureCaps(
                    min = exposure.exposureCompensationRange.lower * exposureStep,
                    max = exposure.exposureCompensationRange.upper * exposureStep,
                    step = exposureStep.coerceAtLeast(1).toUInt(),
                    lock = aeLockAvailable,
                )
            } else {
                null
            },
            whiteBalance = whiteBalanceModes.takeIf { it.isNotEmpty() }
                ?.let { WebcamWhiteBalanceCaps(modes = it, kelvinMin = null, kelvinMax = null) },
            state = WebcamControlState(
                focus = focusState,
                focusDistance = focusDistance?.toUInt(),
                exposureCompensation = exposure.exposureCompensationIndex * exposureStep,
                exposureLocked = aeLocked,
                whiteBalance = whiteBalanceState,
                kelvin = null,
            ),
        )
    }

    /**
     * Changes the parts [request] has, all of it or none: a part the camera
     * can't do is refused before any is.
     */
    fun apply(request: WebcamControlRequest): WebcamControlsInfo {
        request.focus?.let { if (it.mode !in focusModes) throw WebcamControlFailure.Unsupported() }
        request.exposure?.let {
            if (it.compensation != null && exposureStep == 0) throw WebcamControlFailure.Unsupported()
            if (it.lock == true && !aeLockAvailable) throw WebcamControlFailure.Unsupported()
        }
        request.whiteBalance?.let { if (it.mode !in whiteBalanceModes) throw WebcamControlFailure.Unsupported() }
        try {
            request.focus?.let { focus(it) }
            request.exposure?.let { exposure ->
                exposure.compensation?.let { compensation ->
                    val range = cameraInfo.exposureState.exposureCompensationRange
                    val index = WebcamControlMap.exposureIndex(compensation, exposureStep, range.lower, range.upper)
                    watch("exposure", camera.cameraControl.setExposureCompensationIndex(index))
                }
                exposure.lock?.let { aeLocked = it }
            }
            request.whiteBalance?.let { whiteBalanceState = it.mode }
            push()
        } catch (e: WebcamControlFailure) {
            throw e
        } catch (e: RuntimeException) {
            throw WebcamControlFailure.Failed(e.javaClass.name)
        }
        return info()
    }

    private fun focus(focus: WebcamFocus) {
        val control = camera.cameraControl
        when (focus.mode) {
            WebcamControlMap.FOCUS_POINT -> {
                val point = focus.point ?: throw WebcamControlFailure.Failed("no point")
                val action = pointAction(point.x.toFloat() / WebcamControlMap.THOUSAND, point.y.toFloat() / WebcamControlMap.THOUSAND, focus.hold)
                afOption = null
                focusDistance = null
                // It meters there too, which lifts an exposure lock.
                aeLocked = false
                focusState = if (focus.hold) WebcamControlMap.FOCUS_LOCKED else WebcamControlMap.FOCUS_CONTINUOUS
                watch("focus point", control.startFocusAndMetering(action))
            }
            WebcamControlMap.FOCUS_LOCKED -> {
                watch("focus lock", control.cancelFocusAndMetering())
                afOption = CameraMetadata.CONTROL_AF_MODE_AUTO
                focusDistance = null
                focusState = WebcamControlMap.FOCUS_LOCKED
            }
            WebcamControlMap.FOCUS_MANUAL -> {
                watch("focus manual", control.cancelFocusAndMetering())
                afOption = CameraMetadata.CONTROL_AF_MODE_OFF
                focusDistance = (focus.distance ?: throw WebcamControlFailure.Failed("no distance")).toInt()
                focusState = WebcamControlMap.FOCUS_MANUAL
            }
            else -> {
                watch("focus", control.cancelFocusAndMetering())
                afOption = null
                focusDistance = null
                focusState = WebcamControlMap.FOCUS_CONTINUOUS
            }
        }
    }

    /** Tap to focus and meter at a point of the picture, in 0..1 from its top left. */
    private fun pointAction(x: Float, y: Float, hold: Boolean): FocusMeteringAction {
        val point = SurfaceOrientedMeteringPointFactory(1f, 1f, preview).createPoint(x, y)
        val builder = FocusMeteringAction.Builder(point, FocusMeteringAction.FLAG_AF or FocusMeteringAction.FLAG_AE)
        if (hold) builder.disableAutoCancel() else builder.setAutoCancelDuration(AUTO_CANCEL_SECONDS, TimeUnit.SECONDS)
        return builder.build()
    }

    /** The request options the camera is to have now: each one the user has changed, and only those. */
    private fun push() {
        val options = CaptureRequestOptions.Builder()
        afOption?.let { options.setCaptureRequestOption(CaptureRequest.CONTROL_AF_MODE, it) }
        focusDistance?.let {
            options.setCaptureRequestOption(
                CaptureRequest.LENS_FOCUS_DISTANCE,
                WebcamControlMap.diopters(it, nearestDiopters),
            )
        }
        if (aeLocked) options.setCaptureRequestOption(CaptureRequest.CONTROL_AE_LOCK, true)
        when (whiteBalanceState) {
            WebcamControlMap.WB_AUTO -> {}
            WebcamControlMap.WB_LOCKED -> options.setCaptureRequestOption(CaptureRequest.CONTROL_AWB_LOCK, true)
            else -> WebcamControlMap.whiteBalancePresets[whiteBalanceState]?.let {
                options.setCaptureRequestOption(CaptureRequest.CONTROL_AWB_MODE, it)
            }
        }
        watch("options", Camera2CameraControl.from(camera.cameraControl).setCaptureRequestOptions(options.build()))
    }

    private fun watch(what: String, future: ListenableFuture<*>) {
        // A focus that a newer one or the camera's own replaced ends "cancelled": not worth more than a line.
        future.addListener(
            { runCatching { future.get() }.onFailure { Log.i(TAG, "webcam $what: ${it.message}") } },
            Runnable::run,
        )
    }

    private companion object {
        const val TAG = "CameraControls"

        /** How long a tapped focus lasts before the camera's own autofocus is back, as on the phone's camera. */
        const val AUTO_CANCEL_SECONDS = 4L
    }
}
