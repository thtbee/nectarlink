// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.webcam

import android.graphics.SurfaceTexture
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Renders CameraX frames from an input [SurfaceTexture] into a [MediaCodec]
 * encoder input [Surface], accounting for the sensor rotation already present
 * in `SurfaceTexture.getTransformMatrix(stMatrix)` and applying an
 * aspect-preserving `FIT_CENTER` quad so the encoded H.264 stream is always
 * upright and never stretched in either portrait or landscape phone orientations.
 */
internal class GlSurfacePipe(
    private val srcWidth: Int,
    private val srcHeight: Int,
    private val dstWidth: Int,
    private val dstHeight: Int,
    private val encoderInputSurface: Surface,
    initialRotationDegrees: Int,
    initialMirror: Boolean,
) : SurfaceTexture.OnFrameAvailableListener {

    private val thread = HandlerThread("webcam-gl-${dstWidth}x${dstHeight}").apply { start() }
    private val handler = Handler(thread.looper)

    @Volatile private var sensorRotationDegrees: Int = ((initialRotationDegrees % 360) + 360) % 360
    @Volatile private var displayRotationDegrees: Int = 0
    @Volatile private var mirrorHorizontally: Boolean = initialMirror
    @Volatile private var released = false

    private var eglDisplay: EGLDisplay = EGL14.EGL_NO_DISPLAY
    private var eglConfig: EGLConfig? = null
    private var eglContext: EGLContext = EGL14.EGL_NO_CONTEXT
    private var eglSurface: EGLSurface = EGL14.EGL_NO_SURFACE
    private var currentSurface: EGLSurface = EGL14.EGL_NO_SURFACE
    private var oesTexId: Int = 0
    private var program: Int = 0
    private var aPositionLoc: Int = 0
    private var aTexCoordLoc: Int = 0
    private var uStMatrixLoc: Int = 0

    private var surfaceTexture: SurfaceTexture? = null
    var inputSurface: Surface? = null
        private set

    private val stMatrix = FloatArray(16)
    private val quad = FrameQuad(srcWidth, srcHeight, dstWidth, dstHeight)

    /**
     * Where the camera's picture sits in the encoded frame; the rest is bars. It
     * changes when the phone turns, so the stream's config is sent again.
     */
    val picture: FrameQuad.PictureBox get() = quad.picture
    private var lastTimestampNs = Long.MIN_VALUE
    @Volatile private var previewTarget: WebcamPreviewTarget? = null
    private var previewWindow = EGL14.EGL_NO_SURFACE
    private var previewWindowTarget: WebcamPreviewTarget? = null
    private var previewQuad: FrameQuad? = null

    fun setPreviewTarget(target: WebcamPreviewTarget?) {
        if (released) return
        previewTarget = target
        if (target == null) handler.post { if (!released && previewTarget == null) releasePreviewWindow() }
    }

    init {
        val ready = CountDownLatch(1)
        handler.post {
            try {
                initGl()
            } finally {
                ready.countDown()
            }
        }
        ready.await(3, TimeUnit.SECONDS)
    }

    fun setTransform(sensorRotationDegrees: Int, displayRotationDegrees: Int) {
        this.sensorRotationDegrees = ((sensorRotationDegrees % 360) + 360) % 360
        this.displayRotationDegrees = ((displayRotationDegrees % 360) + 360) % 360
    }

    fun updateTransform(rotationDeg: Int, mirror: Boolean) {
        sensorRotationDegrees = ((rotationDeg % 360) + 360) % 360
        mirrorHorizontally = mirror
    }

    override fun onFrameAvailable(st: SurfaceTexture?) {
        if (released) return
        // SurfaceTexture dispatches this callback on our GL handler already.
        drawFrame()
    }

    fun release() {
        if (released) return
        released = true
        val done = CountDownLatch(1)
        handler.post {
            try {
                releaseGl()
            } finally {
                done.countDown()
            }
        }
        done.await(1, TimeUnit.SECONDS)
        thread.quitSafely()
    }

    private fun initGl() {
        eglDisplay = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        if (eglDisplay === EGL14.EGL_NO_DISPLAY) return
        val version = IntArray(2)
        if (!EGL14.eglInitialize(eglDisplay, version, 0, version, 1)) {
            eglDisplay = EGL14.EGL_NO_DISPLAY
            return
        }

        val attribList = intArrayOf(
            EGL14.EGL_RED_SIZE, 8,
            EGL14.EGL_GREEN_SIZE, 8,
            EGL14.EGL_BLUE_SIZE, 8,
            EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
            EGLExt.EGL_RECORDABLE_ANDROID, 1,
            EGL14.EGL_NONE,
        )
        val configs = arrayOfNulls<EGLConfig>(1)
        val numConfigs = IntArray(1)
        if (!EGL14.eglChooseConfig(eglDisplay, attribList, 0, configs, 0, 1, numConfigs, 0) || numConfigs[0] <= 0) {
            return
        }
        val config = configs[0] ?: return
        eglConfig = config

        val ctxAttribs = intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE)
        eglContext = EGL14.eglCreateContext(eglDisplay, config, EGL14.EGL_NO_CONTEXT, ctxAttribs, 0)
        if (eglContext === EGL14.EGL_NO_CONTEXT) return

        val surfaceAttribs = intArrayOf(EGL14.EGL_NONE)
        eglSurface = EGL14.eglCreateWindowSurface(eglDisplay, config, encoderInputSurface, surfaceAttribs, 0)
        if (eglSurface === EGL14.EGL_NO_SURFACE) return
        if (!makeEncoderSurfaceCurrent()) return

        program = createProgram(VERTEX_SHADER, FRAGMENT_SHADER)
        if (program == 0) return
        aPositionLoc = GLES20.glGetAttribLocation(program, "aPosition")
        aTexCoordLoc = GLES20.glGetAttribLocation(program, "aTexCoord")
        uStMatrixLoc = GLES20.glGetUniformLocation(program, "uStMatrix")

        val texIds = IntArray(1)
        GLES20.glGenTextures(1, texIds, 0)
        oesTexId = texIds[0]
        if (oesTexId == 0) return
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, oesTexId)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)

        val st = SurfaceTexture(oesTexId)
        st.setDefaultBufferSize(srcWidth, srcHeight)
        st.setOnFrameAvailableListener(this, handler)
        surfaceTexture = st
        inputSurface = Surface(st)
    }

    private fun makeEncoderSurfaceCurrent(): Boolean {
        if (eglDisplay === EGL14.EGL_NO_DISPLAY || eglSurface === EGL14.EGL_NO_SURFACE || eglContext === EGL14.EGL_NO_CONTEXT) {
            currentSurface = EGL14.EGL_NO_SURFACE
            return false
        }
        val ok = EGL14.eglMakeCurrent(eglDisplay, eglSurface, eglSurface, eglContext)
        currentSurface = if (ok) eglSurface else EGL14.EGL_NO_SURFACE
        return ok
    }

    private fun drawFrame() {
        if (released) return
        val st = surfaceTexture ?: return
        if (eglDisplay === EGL14.EGL_NO_DISPLAY || eglSurface === EGL14.EGL_NO_SURFACE || program == 0) return

        runCatching {
            st.updateTexImage()
            st.getTransformMatrix(stMatrix)
        }.onFailure { return }

        val tsNs = st.timestamp
        if (tsNs == lastTimestampNs) return

        // stMatrix is column-major 4x4: stMatrix[0] is dU/dX, stMatrix[1] is dV/dX.
        val stSwapsAxes = kotlin.math.abs(stMatrix[1]) > kotlin.math.abs(stMatrix[0])
        // If stMatrix already rotated the sensor to Surface.ROTATION_0, we only need
        // to compensate for displayRotationDegrees (0 in portrait, 90 in landscape-left,
        // 270 in landscape-right, 180 upside-down). Otherwise apply sensorRotationDegrees.
        val effectiveRot = if (stSwapsAxes) {
            ((displayRotationDegrees % 360) + 360) % 360
        } else {
            ((sensorRotationDegrees % 360) + 360) % 360
        }

        quad.update(effectiveRot, stSwapsAxes, mirrorHorizontally && !stSwapsAxes)

        if (renderSurface(eglSurface, dstWidth, dstHeight, quad, tsNs)) lastTimestampNs = tsNs

        val target = previewTarget
        if (target == null || !target.surface.isValid) {
            if (previewWindow !== EGL14.EGL_NO_SURFACE) {
                releasePreviewWindow()
            }
            return
        }

        var switchedToPreview = false
        try {
            if (previewWindowTarget !== target) {
                releasePreviewWindow()
                val config = eglConfig ?: return
                previewWindow = EGL14.eglCreateWindowSurface(eglDisplay, config, target.surface, intArrayOf(EGL14.EGL_NONE), 0)
                if (previewWindow === EGL14.EGL_NO_SURFACE) return
                previewWindowTarget = target
                previewQuad = FrameQuad(srcWidth, srcHeight, target.width, target.height)
            }
            val localQuad = previewQuad ?: return
            localQuad.update(effectiveRot, stSwapsAxes, mirrorHorizontally && !stSwapsAxes)
            switchedToPreview = true
            if (!renderSurface(previewWindow, target.width, target.height, localQuad, tsNs)) releasePreviewWindow()
        } catch (_: Exception) {
            // A disappearing display must never end the encoder stream.
            releasePreviewWindow()
        } finally {
            if (switchedToPreview && currentSurface !== eglSurface) {
                makeEncoderSurfaceCurrent()
            }
        }
    }

    private fun renderSurface(surface: EGLSurface, width: Int, height: Int, geometry: FrameQuad, timestampNs: Long): Boolean {
        if (currentSurface !== surface) {
            if (!EGL14.eglMakeCurrent(eglDisplay, surface, surface, eglContext)) {
                currentSurface = EGL14.EGL_NO_SURFACE
                return false
            }
            currentSurface = surface
        }
        GLES20.glViewport(0, 0, width, height)
        GLES20.glClearColor(0.07f, 0.075f, 0.09f, 1f)
        GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
        GLES20.glUseProgram(program)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, oesTexId)
        GLES20.glUniformMatrix4fv(uStMatrixLoc, 1, false, stMatrix, 0)
        val vertices = geometry.buffer
        vertices.position(0)
        GLES20.glVertexAttribPointer(aPositionLoc, 2, GLES20.GL_FLOAT, false, 16, vertices)
        GLES20.glEnableVertexAttribArray(aPositionLoc)
        vertices.position(2)
        GLES20.glVertexAttribPointer(aTexCoordLoc, 2, GLES20.GL_FLOAT, false, 16, vertices)
        GLES20.glEnableVertexAttribArray(aTexCoordLoc)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        if (timestampNs > 0L) EGLExt.eglPresentationTimeANDROID(eglDisplay, surface, timestampNs)
        return EGL14.eglSwapBuffers(eglDisplay, surface)
    }

    private fun releasePreviewWindow() {
        if (previewWindow !== EGL14.EGL_NO_SURFACE) {
            if (currentSurface !== eglSurface) {
                makeEncoderSurfaceCurrent()
            }
            EGL14.eglDestroySurface(eglDisplay, previewWindow)
        }
        previewWindow = EGL14.EGL_NO_SURFACE
        previewWindowTarget = null
        previewQuad = null
    }

    private fun releaseGl() {
        previewTarget = null
        releasePreviewWindow()
        runCatching { inputSurface?.release() }
        inputSurface = null
        runCatching {
            surfaceTexture?.setOnFrameAvailableListener(null)
            surfaceTexture?.release()
        }
        surfaceTexture = null

        if (eglDisplay !== EGL14.EGL_NO_DISPLAY) {
            if (oesTexId != 0 || program != 0) {
                val hasCurrentContext = currentSurface !== EGL14.EGL_NO_SURFACE || makeEncoderSurfaceCurrent()
                if (hasCurrentContext) {
                    if (oesTexId != 0) {
                        GLES20.glDeleteTextures(1, intArrayOf(oesTexId), 0)
                    }
                    if (program != 0) {
                        GLES20.glDeleteProgram(program)
                    }
                }
                oesTexId = 0
                program = 0
            }
            EGL14.eglMakeCurrent(eglDisplay, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
            currentSurface = EGL14.EGL_NO_SURFACE
            if (eglSurface !== EGL14.EGL_NO_SURFACE) {
                EGL14.eglDestroySurface(eglDisplay, eglSurface)
                eglSurface = EGL14.EGL_NO_SURFACE
            }
            if (eglContext !== EGL14.EGL_NO_CONTEXT) {
                EGL14.eglDestroyContext(eglDisplay, eglContext)
                eglContext = EGL14.EGL_NO_CONTEXT
            }
            EGL14.eglTerminate(eglDisplay)
            eglDisplay = EGL14.EGL_NO_DISPLAY
        }
    }

    companion object {
        private const val VERTEX_SHADER = """
            uniform mat4 uStMatrix;
            attribute vec4 aPosition;
            attribute vec4 aTexCoord;
            varying vec2 vTexCoord;
            void main() {
                gl_Position = aPosition;
                vTexCoord = (uStMatrix * aTexCoord).xy;
            }
        """

        private const val FRAGMENT_SHADER = """
            #extension GL_OES_EGL_image_external : require
            precision mediump float;
            varying vec2 vTexCoord;
            uniform samplerExternalOES sTexture;
            void main() {
                gl_FragColor = texture2D(sTexture, vTexCoord);
            }
        """

        private fun compileShader(type: Int, src: String): Int {
            val shader = GLES20.glCreateShader(type)
            if (shader == 0) return 0
            GLES20.glShaderSource(shader, src)
            GLES20.glCompileShader(shader)
            val compiled = IntArray(1)
            GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, compiled, 0)
            if (compiled[0] == 0) {
                GLES20.glDeleteShader(shader)
                return 0
            }
            return shader
        }

        private fun createProgram(vsSource: String, fsSource: String): Int {
            val vs = compileShader(GLES20.GL_VERTEX_SHADER, vsSource)
            if (vs == 0) return 0
            val fs = compileShader(GLES20.GL_FRAGMENT_SHADER, fsSource)
            if (fs == 0) {
                GLES20.glDeleteShader(vs)
                return 0
            }
            val prog = GLES20.glCreateProgram()
            if (prog == 0) {
                GLES20.glDeleteShader(vs)
                GLES20.glDeleteShader(fs)
                return 0
            }
            GLES20.glAttachShader(prog, vs)
            GLES20.glAttachShader(prog, fs)
            GLES20.glLinkProgram(prog)
            // Flag shaders for deletion once linked; GL retains them until the program is deleted.
            GLES20.glDeleteShader(vs)
            GLES20.glDeleteShader(fs)
            val linked = IntArray(1)
            GLES20.glGetProgramiv(prog, GLES20.GL_LINK_STATUS, linked, 0)
            if (linked[0] == 0) {
                GLES20.glDeleteProgram(prog)
                return 0
            }
            return prog
        }
    }
}
