// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.content.Context
import android.content.ContextWrapper
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Build
import android.os.Looper
import android.view.Surface
import app.nectarlink.android.mirror.EncoderSize
import java.io.DataOutputStream
import java.io.OutputStream
import kotlin.math.roundToInt

/**
 * An app in a window of its own (Elevated): a virtual display of its own,
 * made by the shell-side helper (apps may not put other apps on their
 * displays). A surface encoder captures that display, and the app starts on it.
 * Packets written to [out] use `u32 length | u8 kind | u64 time_us | data`.
 * Kind 0 carries four u32 fields: width, height, display ID, and codec ID
 * (1: H.264, 2: H.265, 3: AV1). Kinds 1 and 2 carry frames and keyframes.
 * Kind 3, last if at all, says in UTF-8 why the window ended: the app
 * couldn't start (`am start`'s error), for the PC to show (#760).
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
class AppDisplay(
    private val width: Int,
    private val height: Int,
    private val dpi: Int,
    private val bitrate: Int,
    private val fps: Int,
    private val codecName: String = "h264",
    /** Wakes the phone; a window on a plain display needs it awake (#152). */
    private val wakePhone: () -> Unit = {},
    /** Whether this phone's window displays sleep with it, whatever they say ([WindowWake]). */
    private val sleepsWithPhone: Boolean = false,
    /** Whether the phone is woken, dark, for app windows now. */
    private val wokenForWindows: () -> Boolean = { false },
    /** Counts as use of the phone's own screen while it's woken for windows, every few seconds. */
    private val keepPhoneActive: () -> Unit = {},
) {
    /** An encoder at [width] x [height]: the size asked for, or less if that's all it takes (#1225). */
    private data class EncodedSurface(
        val codecName: String,
        val codec: MediaCodec,
        val surface: Surface,
        val width: Int,
        val height: Int,
    )

    @Volatile private var running = true
    /** What `am start` said went wrong, if it did. */
    @Volatile private var launchError: String? = null
    /** Why the window ended, written last ([KIND_END]). */
    @Volatile private var endReason: String? = null
    @Volatile private var nextSize: Triple<Int, Int, Int>? = null
    /** The display's size and density now, to turn it with its app. */
    @Volatile private var size = Triple(width, height, dpi)
    private var lastRotationCheck = 0L
    /** Whether the display may turn to its app's shape now. */
    private val turns = AppTurns()
    private var display: VirtualDisplay? = null
    /** Owns [display] when it has one; closed after it. */
    private var device: VirtualDevice? = null

    /** The display's ID, once made. */
    var displayId: Int = -1
        private set

    /**
     * Streams until [stop] or until [out] fails; starts [pkg] on the display first (or mirrors the
     * main screen when `pkg == "-"`). With [continues], it goes on with what the app has open on
     * the phone, where there is something ([OpenOnPhone]). With [unlessInFront], it ends at once
     * when the phone's own screen shows the app.
     */
    fun run(
        pkg: String,
        out: OutputStream,
        userId: Int = 0,
        cloned: Boolean = false,
        continues: Boolean = false,
        unlessInFront: Boolean = false,
    ) {
        val fullScreen = pkg == "-"
        val isDesktop = pkg == DesktopMode.APP
        val openOnPhone = if (fullScreen || isDesktop) null else OpenOnPhone.forWindow(pkg, userId)
        if (unlessInFront && openOnPhone?.inFront() == true) {
            InputServer.diag("app window: not opened again, its app is in front on the phone")
            return
        }
        val taken = if (continues) openOnPhone?.find() else null
        // The size and density last asked for, and the ones the encoder took.
        var askedW = width
        var askedH = height
        var askedDpi = dpi
        var curW = width
        var curH = height
        var curDpi = dpi
        // Whether this window forced its display's density, to take it off at the end.
        var densityForced = false
        var codec: MediaCodec? = null
        var surface: Surface? = null
        val data = DataOutputStream(out.buffered(1 shl 16))
        try {
            val first = createEncoder(curW, curH)
            codec = first.codec
            surface = first.surface
            curW = first.width
            curH = first.height
            if (!fullScreen) {
                curDpi = encoderScaledDpi(askedW, askedH, curW, curH, askedDpi)
            }
            size = Triple(curW, curH, curDpi)
            var appDisplayPublic = true
            var appDisplayReqFlags = 0
            val made = if (fullScreen) {
                createMirrorDisplay(curW, curH, curDpi, first.surface)
            } else {
                val created = if (isDesktop) {
                    createDesktop(curW, curH, curDpi, first.surface, data) ?: return
                } else {
                    createDisplay(curW, curH, curDpi, first.surface, keepsTasks = taken != null)
                }
                appDisplayPublic = created.public
                appDisplayReqFlags = created.requestedFlags
                created.display
            }
            display = made
            displayId = if (fullScreen) 0 else made.display.displayId
            if (!fullScreen) {
                val actualFlags = runCatching { made.display.flags }.getOrDefault(-1)
                val via = if (device != null) "vdm(device=${VirtualDevice.deviceIdOf(displayId) ?: -1})" else "plain"
                InputServer.diag(
                    "app display id=$displayId via=$via public=$appDisplayPublic " +
                        "reqFlags=0x${appDisplayReqFlags.toString(16)} actualFlags=0x${actualFlags.toString(16)} " +
                        "sdk=${Build.VERSION.SDK_INT}",
                )
                hideIme(displayId)
            }
            codecForKeyframes = first.codec
            writeConfig(data, curW, curH, displayId, first.codecName)
            if (!fullScreen) {
                stayInteractive(displayId)
                // An app doesn't come up on a display that's asleep: wake the
                // phone (its own screen kept dark) before starting it (#1221).
                // A plain display's window woke it when the display was made.
                val phone = if (sleepsWithPhone) phoneInteractive?.invoke() else null
                if (WindowWake.wakeToStart(displayInteractive?.invoke(), phone, sleepsWithPhone, plainDisplay = device == null)) {
                    wakePhone()
                }
                if (isDesktop) {
                    startDesktop(displayId)
                } else {
                    openOnPhone?.note()
                    if (taken == null || openOnPhone?.take(taken, displayId) != true) launch(pkg, displayId, userId, cloned)
                    watchActivities(displayId)
                }
                keepActive(displayId)
            }
            while (running) {
                val activeCodec = codec ?: break
                drain(activeCodec, data)
                if (!running) break
                val (newW, newH, newDpi) = nextSize ?: continue
                nextSize = null
                if (newW == askedW && newH == askedH && newDpi == askedDpi) continue
                if (newW == askedW && newH == askedH) {
                    // Only the density changed: the picture's size stays, so
                    // the encoder does too, and nothing restarts.
                    val effectiveDpi = encoderScaledDpi(askedW, askedH, curW, curH, newDpi)
                    askedDpi = newDpi
                    if (effectiveDpi == curDpi) continue
                    made.resize(curW, curH, effectiveDpi)
                    if (forceDensity(fullScreen, displayId, effectiveDpi)) densityForced = true
                    curDpi = effectiveDpi
                    size = Triple(curW, curH, curDpi)
                    continue
                }
                codecForKeyframes = null
                runCatching { activeCodec.stop() }
                runCatching { activeCodec.release() }
                codec = null
                runCatching { surface?.release() }
                surface = null
                val next = createEncoder(newW, newH)
                codec = next.codec
                surface = next.surface
                codecForKeyframes = next.codec
                val effectiveDpi = encoderScaledDpi(newW, newH, next.width, next.height, newDpi)
                made.resize(next.width, next.height, effectiveDpi)
                made.surface = next.surface
                val densityChanged = shouldForceDensityOnResize(curDpi, effectiveDpi)
                askedW = newW
                askedH = newH
                askedDpi = newDpi
                curW = next.width
                curH = next.height
                curDpi = effectiveDpi
                size = Triple(curW, curH, curDpi)
                writeConfig(data, curW, curH, displayId, next.codecName)
                if (densityChanged && forceDensity(fullScreen, displayId, effectiveDpi)) {
                    densityForced = true
                }
            }
            endReason?.let { reason ->
                runCatching {
                    write(data, KIND_END, 0, reason.toByteArray(Charsets.UTF_8))
                    data.flush()
                }
            }
        } finally {
            // Before the display goes, and what's on it with it.
            if (displayId > 0) openOnPhone?.giveBack(displayId, endOthers = taken != null)
            if (mayForceDensity(fullScreen, displayId) &&
                resetDensityAtEnd(densityForced, WindowDensity.shared.densityOf(displayId), curDpi)
            ) {
                forceDensity(fullScreen, displayId, null)
            }
            if (isDesktop && displayId > 0) desktop.forget(displayId)
            running = false
            codecForKeyframes = null
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
            runCatching { surface?.release() }
            display?.release()
            display = null
            device?.close()
            device = null
        }
    }

    fun stop() {
        running = false
    }

    /**
     * An app that only runs one way up (a landscape-only game in a portrait
     * window, #126) turns the display (it rotates with its content). The
     * picture then came out on its side and taps landed elsewhere, so the
     * display takes the app's shape instead: the same size the other way
     * round, which the PC's window follows. Once per size ([AppTurns]), so
     * it can't flip back and forth (#1040).
     */
    private fun followAppOrientation() {
        // Not the phone's own screen (mirroring it uses this loop too).
        if (displayId <= 0) return
        val now = android.os.SystemClock.uptimeMillis()
        if (now - lastRotationCheck < ROTATION_CHECK_MS) return
        lastRotationCheck = now
        val rotation = runCatching { display?.display?.rotation }.getOrNull() ?: return
        val sideways = rotation == Surface.ROTATION_90 || rotation == Surface.ROTATION_270
        val (w, h, d) = size
        val (turnedW, turnedH) = turns.next(w, h, sideways) ?: return
        nextSize = Triple(turnedW, turnedH, d)
    }

    fun resize(w: Int, h: Int, newDpi: Int) {
        nextSize = Triple(w, h, newDpi)
    }

    @Volatile private var codecForKeyframes: MediaCodec? = null
    private val keyframeAsks = app.nectarlink.android.mirror.KeyframeAsks()

    /** The PC's decoder lost its place: a keyframe next. */
    fun requestKeyframe() {
        val codec = codecForKeyframes ?: return
        // Every frame dropped on a slow link asks again; the next one asked after the interval goes through.
        if (!keyframeAsks.take(android.os.SystemClock.elapsedRealtime())) return
        runCatching {
            codec.setParameters(android.os.Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
        }
    }

    private fun mimeForCodec(name: String): String = when (name.lowercase()) {
        "h265", "hevc" -> MediaFormat.MIMETYPE_VIDEO_HEVC
        "av1" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            "video/av01"
        } else {
            throw UnsupportedOperationException("AV1 requires Android 10+")
        }
        else -> MediaFormat.MIMETYPE_VIDEO_AVC
    }

    private fun createEncoderForCodec(name: String, askedW: Int, askedH: Int): EncodedSurface {
        val mime = mimeForCodec(name)
        val codec = MediaCodec.createEncoderByType(mime)
        val (w, h) = EncoderSize.fit(askedW, askedH, EncoderSize.limits(codec, mime))
        if (w != askedW || h != askedH) {
            android.util.Log.i("AppDisplay", "${codec.name} can't take ${askedW}x$askedH; encoding at ${w}x$h")
        }
        val format = MediaFormat.createVideoFormat(mime, w, h).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, bitrate)
            setInteger(MediaFormat.KEY_FRAME_RATE, fps)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 10)
            // Frames only when the picture changes; repeat now and then so a
            // still app still reaches a PC that just joined.
            setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 100_000)
            setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
            setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                // KEY_FRAME_RATE describes the stream but does not cap a
                // 90/120 Hz display feeding a surface-input encoder.
                setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, fps.toFloat())
                setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                setInteger(MediaFormat.KEY_LATENCY, 1)
            }
        }
        var surface: Surface? = null
        try {
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            surface = codec.createInputSurface()
            codec.start()
            return EncodedSurface(name, codec, surface, w, h)
        } catch (error: Exception) {
            runCatching { surface?.release() }
            runCatching { codec.release() }
            throw error
        }
    }

    private fun createEncoder(w: Int, h: Int): EncodedSurface {
        if (codecName != "h264") {
            try {
                return createEncoderForCodec(codecName, w, h)
            } catch (error: Exception) {
                android.util.Log.i("AppDisplay", "$codecName screen encoder unavailable; using H.264", error)
            }
        }
        return try {
            createEncoderForCodec("h264", w, h)
        } catch (error: Exception) {
            // An encoder may say it takes the phone's own size (#1535) and then not start at it.
            val (smallerW, smallerH) = withinUsualSize(w, h) ?: throw error
            android.util.Log.i("AppDisplay", "no encoder at ${w}x$h; trying ${smallerW}x$smallerH", error)
            createEncoderForCodec("h264", smallerW, smallerH)
        }
    }

    private fun writeConfig(
        out: DataOutputStream,
        width: Int,
        height: Int,
        displayId: Int,
        codec: String,
    ) {
        val codecId = when (codec) {
            "h264" -> CODEC_ID_H264
            "h265" -> CODEC_ID_H265
            "av1" -> CODEC_ID_AV1
            else -> error("Unsupported screen codec: $codec")
        }
        write(out, KIND_CONFIG, 0, ByteArray(16).also {
            java.nio.ByteBuffer.wrap(it).putInt(width).putInt(height).putInt(displayId).putInt(codecId)
        })
        out.flush()
    }

    private fun drain(codec: MediaCodec, out: DataOutputStream) {
        val info = MediaCodec.BufferInfo()
        var parameters = ByteArray(0)
        while (running && nextSize == null) {
            followAppOrientation()
            val index = codec.dequeueOutputBuffer(info, 50_000)
            if (index < 0) continue
            val buffer = codec.getOutputBuffer(index)
            if (buffer != null && info.size > 0) {
                val bytes = ByteArray(info.size)
                buffer.position(info.offset)
                buffer.get(bytes)
                when {
                    info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0 -> parameters = bytes
                    info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0 -> {
                        write(out, KIND_KEYFRAME, info.presentationTimeUs, parameters + bytes)
                        out.flush()
                    }
                    else -> {
                        write(out, KIND_FRAME, info.presentationTimeUs, bytes)
                        out.flush()
                    }
                }
            }
            codec.releaseOutputBuffer(index, false)
            if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return
        }
    }

    private fun write(out: DataOutputStream, kind: Int, timeUs: Long, bytes: ByteArray) {
        out.writeInt(1 + 8 + bytes.size)
        out.writeByte(kind)
        out.writeLong(timeUs)
        out.write(bytes)
    }

    private fun createMirrorDisplay(w: Int, h: Int, d: Int, surface: Surface): VirtualDisplay {
        // 1. Android 11+ hidden static helper DisplayManager.createVirtualDisplay(name, width, height, displayIdToMirror, surface)
        runCatching {
            val m = DisplayManager::class.java.getMethod(
                "createVirtualDisplay",
                String::class.java,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Int::class.javaPrimitiveType,
                Surface::class.java,
            )
            val vd = m.invoke(null, "NectarlinkScreen", w, h, 0, surface) as? VirtualDisplay
            if (vd != null) return vd
        }
        // 2. Shell DisplayManager instance with VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR
        val constructor = DisplayManager::class.java.getDeclaredConstructor(Context::class.java)
        constructor.isAccessible = true
        val manager = constructor.newInstance(ShellContext.get())
        @SuppressLint("WrongConstant")
        return runCatching {
            manager.createVirtualDisplay(
                "NectarlinkScreen",
                w,
                h,
                d,
                surface,
                PUBLIC or DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR or DisplayManager.VIRTUAL_DISPLAY_FLAG_PRESENTATION,
            )
        }.getOrElse {
            manager.createVirtualDisplay(
                "NectarlinkScreen",
                w,
                h,
                d,
                surface,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            )
        }
    }

    private data class CreatedDisplay(
        val display: VirtualDisplay,
        val public: Boolean,
        val requestedFlags: Int,
    )

    private fun createDisplay(w: Int, h: Int, d: Int, surface: Surface, keepsTasks: Boolean): CreatedDisplay =
        try {
            createDisplay(w, h, d, surface, public = true, keepsTasks)
        } catch (e: SecurityException) {
            // A public display mirrors unless it shows only its own content, and stock
            // Android lets the shell make one that doesn't. Some ROMs mirror it anyway
            // and then want CAPTURE_VIDEO_OUTPUT, which the shell only has from Android
            // 14 (#136). A private display needs no such permission, and the shell
            // owns it, so it can still start the app there.
            if (e.message?.contains("CAPTURE_VIDEO_OUTPUT") != true) throw e
            System.err.println("a public display was refused (${e.message}); making a private one")
            createDisplay(w, h, d, surface, public = false, keepsTasks)
        }

    private fun createDisplay(w: Int, h: Int, d: Int, surface: Surface, public: Boolean, keepsTasks: Boolean): CreatedDisplay {
        val sdk = Build.VERSION.SDK_INT
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val vdmFlags = displayFlags(sdk, public, virtualDevice = true, keepsTasks)
            ownedDisplay(w, h, d, surface, vdmFlags)?.let { return CreatedDisplay(it, public, vdmFlags) }
        }
        wakePhone()
        val plainFlags = displayFlags(sdk, public, virtualDevice = false, keepsTasks)
        val constructor = DisplayManager::class.java.getDeclaredConstructor(Context::class.java)
        constructor.isAccessible = true
        val manager = constructor.newInstance(ShellContext.get())
        // Some of the flags are hidden ones (TRUSTED, OWN_FOCUS...), which
        // the shell may use.
        @SuppressLint("WrongConstant")
        return CreatedDisplay(manager.createVirtualDisplay("Nectarlink", w, h, d, surface, plainFlags), public, plainFlags)
    }

    /** What makes a display the phone's desktop. */
    private val desktop = DesktopDisplay()

    /**
     * The display for the phone's desktop: a plain one, as Android has no desktop on a virtual
     * device's, under a name of its own, so nothing Android remembers of it reaches an app
     * window's. Null when Android refuses it, which [out] then says.
     */
    private fun createDesktop(w: Int, h: Int, d: Int, surface: Surface, out: DataOutputStream): CreatedDisplay? =
        runCatching {
            wakePhone()
            val flags = desktopFlags(Build.VERSION.SDK_INT)
            val constructor = DisplayManager::class.java.getDeclaredConstructor(Context::class.java)
            constructor.isAccessible = true
            val manager = constructor.newInstance(ShellContext.get())
            @SuppressLint("WrongConstant")
            val made = manager.createVirtualDisplay(DESKTOP_NAME, w, h, d, surface, flags)
            CreatedDisplay(checkNotNull(made) { "no display" }, public = true, requestedFlags = flags)
        }.getOrElse { e ->
            InputServer.diag("desktop: Android refused its display: $e")
            write(out, KIND_END, 0, DesktopMode.NO_DISPLAY.toByteArray(Charsets.UTF_8))
            out.flush()
            null
        }

    /**
     * Has apps on [display] open as windows, and waits for the phone to put its desktop there.
     * Ends the window saying which of the two didn't happen: without windows it would only be one
     * big app, and without a desktop nothing but black.
     */
    private fun startDesktop(display: Int) {
        val problem = desktop.useWindows(display)
        if (problem != null) {
            endReason = problem
            running = false
            return
        }
        Thread({
            try {
                desktop.awaitHome(goesOn = { running }) { visibleTasks(display)?.size }?.let { why ->
                    endReason = why
                    running = false
                }
            } catch (_: InterruptedException) {
            }
        }, "app-display-desktop").apply {
            isDaemon = true
            start()
        }
    }

    /**
     * A display owned by a virtual device, which runs while the phone sleeps
     * (see [VirtualDevice]), or null to make a plain one.
     */
    @androidx.annotation.RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    private fun ownedDisplay(w: Int, h: Int, d: Int, surface: Surface, flags: Int): VirtualDisplay? {
        val owner = VirtualDevice.create() ?: return null
        return runCatching {
            owner.createVirtualDisplay("Nectarlink", w, h, d, surface, flags)
        }.onSuccess { device = owner }.onFailure {
            System.err.println("no display on the virtual device: $it")
            owner.close()
        }.getOrNull()
    }

    /**
     * Forces (or with `null` resets) the density of an app window's own
     * display, through the window manager: resizing a display to the size it
     * has with another density reached the app only seconds later, or with the
     * next touch; this is applied at once. Taken off when the window closes,
     * as it's remembered by the display's name, which another window may get.
     * Never the phone's screen: a forced density on it would stay
     * after the window, and after a restart. [WindowDensity] watches the
     * phone's screen while it does this, and stops for good if it changes
     * (#1421). Whether it was applied.
     */
    private fun forceDensity(fullScreen: Boolean, display: Int, dpi: Int?): Boolean =
        mayForceDensity(fullScreen, display) && WindowDensity.shared.force(display, dpi)

    /** Hides the soft keyboard on this virtual display so typing from the PC never pops it up on the phone. */
    private fun hideIme(display: Int) {
        val hidden = runCatching {
            val wmg = Class.forName("android.view.WindowManagerGlobal")
            val wm = wmg.getMethod("getWindowManagerService").invoke(null) ?: return@runCatching false
            wm.javaClass
                .getMethod("setDisplayImePolicy", Int::class.javaPrimitiveType, Int::class.javaPrimitiveType)
                .invoke(wm, display, DISPLAY_IME_POLICY_HIDE)
            true
        }.getOrDefault(false)
        if (!hidden) {
            runCatching {
                Runtime.getRuntime().exec(arrayOf("wm", "set-display-ime-policy", display.toString(), "hide")).waitFor()
            }
        }
    }

    private fun launch(pkg: String, display: Int, userId: Int, cloned: Boolean) {
        val command = launchCommand(pkg, display, userId, cloned, ::launcherActivity)
        // One that hangs leaves the window without its app, and is given up: closing the window still works.
        val said = InputServer.runForResult(command.asList(), timeoutMs = LAUNCH_MS)?.second
            ?: "Error: starting the app took too long"
        if (said.contains("Error", ignoreCase = true) || said.contains("Warning", ignoreCase = true)) {
            System.err.println("launching $pkg (user $userId): ${said.trim().lines().joinToString(" | ")}")
        }
        launchError = launchFailure(said)
    }

    /** `pkg/.Activity` for the package's launcher activity in [userId], or null. */
    private fun launcherActivity(pkg: String, userId: Int): String? = runCatching {
        val said = InputServer.runForResult(
            listOf(
                "cmd", "package", "resolve-activity", "--brief", "--user", userId.toString(),
                "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", pkg,
            ),
            timeoutMs = LAUNCH_MS,
        )?.second
        val last = said?.lines()?.lastOrNull { it.isNotBlank() }?.trim()
        last?.takeIf { it.startsWith("$pkg/") }
    }.getOrNull()

    /**
     * Tells Android there is activity on [display] every few seconds while
     * the window is open. Otherwise the phone sleeps from inactivity, which
     * stops the app and freezes its window on the PC. The phone's own screen
     * still dims as usual (scrcpy's `--keep-active` does the same).
     */
    private fun keepActive(display: Int) {
        val signal = UserActivity.forDisplay(display) ?: return
        Thread({
            try {
                while (running && signal()) {
                    keepPhoneActive()
                    Thread.sleep(KEEP_ACTIVE_MS)
                }
            } catch (_: InterruptedException) {
            }
        }, "app-display-active").apply {
            isDaemon = true
            start()
        }
    }

    /** Whether [display] is interactive (null: Android can't say); set once it's made. */
    @Volatile private var displayInteractive: (() -> Boolean?)? = null
    private val phoneInteractive: (() -> Boolean?)? by lazy { UserActivity.interactive() }

    /**
     * Whether input sent to this window now would be dropped, its display
     * asleep ([WindowWake.asleep]). Asked before a touch goes to it.
     */
    fun asleepForInput(): Boolean {
        val phone = if (sleepsWithPhone) phoneInteractive?.invoke() else null
        return WindowWake.asleep(displayInteractive?.invoke(), phone, sleepsWithPhone)
    }

    /**
     * A window takes input only while its display is interactive: Android
     * drops injected touches otherwise (keys still go through). A plain
     * display has no interactivity of its own, and HyperOS refuses the
     * virtual device (#483); on some phones a virtual device's display goes
     * to sleep with the phone anyway (#528). Either way locking the phone
     * left its windows view only. When [display] goes to sleep, [wakePhone]
     * wakes the phone again (with its own screen kept dark), checked twice a
     * second. A virtual device's display is asked about on its own, so one
     * that stays awake doesn't wake the phone; where Android can't say, only
     * a plain display's window does. A phone whose window displays sleep with
     * it but say they don't is woken by input instead ([WindowWake]); this
     * only sees its power button pressed while it was.
     */
    private fun stayInteractive(display: Int) {
        val interactive = UserActivity.interactiveDisplay(display)
            ?: UserActivity.interactive().takeIf { device == null }
        displayInteractive = interactive
        if (interactive == null && !sleepsWithPhone) return
        Thread({
            try {
                while (running) {
                    val woken = sleepsWithPhone && wokenForWindows()
                    // The phone is only asked about when its answer can count.
                    val phone = if (woken) phoneInteractive?.invoke() else null
                    if (WindowWake.wakeWhileIdle(interactive?.invoke(), phone, sleepsWithPhone, woken)) wakePhone()
                    Thread.sleep(INTERACTIVE_CHECK_MS)
                }
            } catch (_: InterruptedException) {
            }
        }, "app-display-awake").apply {
            isDaemon = true
            start()
        }
    }

    /**
     * Stops the stream when the app on [display] finishes its last activity, and
     * puts the app back to full screen once if something shrank it ([BackToFullScreen]).
     */
    private fun watchActivities(display: Int) {
        Thread({
            try {
                Thread.sleep(1_500)
                var seen = false
                var emptyCount = 0
                var ticks = 0
                val fullScreen = BackToFullScreen()
                while (running) {
                    val shown = visibleTasks(display)
                    val sized = shown.orEmpty().map { BackToFullScreen.Shown(it, BackToFullScreen.windowingMode(it)) }
                    if (fullScreen.check(sized)) {
                        InputServer.diag("app window: the app was in a small window; asked for full screen, once")
                    }
                    // When Android can't tell, the window stays open: closing
                    // someone's window by mistake is worse than a stale picture.
                    if (shown == null || shown.isNotEmpty()) {
                        seen = true
                        emptyCount = 0
                    } else if (seen || ticks >= 15) {
                        emptyCount++
                        if (emptyCount >= 2) {
                            System.err.println("the app on display $display closed")
                            // Never there at all: why it didn't start, when Android said.
                            if (!seen) endReason = launchError
                            running = false
                            break
                        }
                    }
                    ticks++
                    Thread.sleep(1_000)
                }
            } catch (_: InterruptedException) {
            }
        }, "app-display-watch").apply {
            isDaemon = true
            start()
        }
    }

    /** The display's visible tasks, asked of the activity manager (Android 12+); null when it can't tell. */
    @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun visibleTasks(display: Int): List<Any>? = runCatching {
        val service = Class.forName("android.app.ActivityTaskManager").getMethod("getService").invoke(null)
            ?: return@runCatching null
        val tasks = service.javaClass
            .getMethod("getAllRootTaskInfosOnDisplay", Int::class.javaPrimitiveType)
            .invoke(service, display) as List<*>
        tasks.filterNotNull().filter { task ->
            val visible = runCatching { task.javaClass.getField("visible").getBoolean(task) }.getOrDefault(true)
            val children = runCatching { (task.javaClass.getField("childTaskIds").get(task) as IntArray).size }.getOrDefault(1)
            visible && children > 0
        }
    }.getOrNull()

    companion object {
        /**
         * `am start` for [pkg] on [display] in [userId]'s profile. By its launcher
         * activity's name ([resolveActivity] asks for it in a user): a package-only
         * launcher intent isn't resolved on some phones (Samsung's One UI answers
         * "intent not resolved"), and nothing would open.
         *
         * With the action and category a home screen starts apps with: Android then knows the app's
         * icon on the phone for the same start, and goes on where the window was. Without them it
         * put a new first screen on top.
         */
        internal fun launchCommand(
            pkg: String,
            display: Int,
            userId: Int,
            cloned: Boolean = false,
            resolveActivity: (String, Int) -> String?,
        ): Array<String> {
            // A work app by its own profile's activity: the same app in the
            // personal profile can be another version. Some OEM clone profiles
            // only resolve their launcher in the owner.
            val activity = resolveActivity(pkg, userId)
                ?: if (cloned) resolveActivity(pkg, 0) else null
            val target = arrayOf("-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER") +
                (activity?.let { arrayOf("-n", it) } ?: arrayOf("-p", pkg))
            val userArgs = if (userId > 0) arrayOf("--user", userId.toString()) else emptyArray()
            return arrayOf("am", "start") + userArgs +
                arrayOf("--display", display.toString(), "--windowingMode", "1") + target +
                arrayOf("-f", (FLAG_NEW_TASK or FLAG_MULTIPLE_TASK).toString())
        }

        const val KIND_CONFIG = 0
        const val KIND_FRAME = 1
        const val KIND_KEYFRAME = 2
        const val KIND_END = 3

        /** The longest end reason sent, in characters (the PC takes 300 bytes). */
        private const val MAX_REASON_CHARS = 200

        /**
         * What went wrong in `am start`'s output ([said]), or null when it
         * started: its error and exception lines (`Error: Activity class
         * {...} does not exist.`, `java.lang.SecurityException: ...`), not
         * its warnings (`Warning: Activity not started, its current task has
         * been brought to the front` is a start).
         */
        internal fun launchFailure(said: String): String? {
            val lines = said.lines().map { it.trim() }.filter { line ->
                line.startsWith("Error", ignoreCase = true) || line.contains("Exception")
            }
            if (lines.isEmpty()) return null
            return lines.distinct().joinToString(" ").take(MAX_REASON_CHARS)
        }
        const val CODEC_ID_H264 = 1
        const val CODEC_ID_H265 = 2
        const val CODEC_ID_AV1 = 3

        /** How often an open window counts as activity; well under any screen timeout. */
        private const val KEEP_ACTIVE_MS = 4_000L
        /** How long finding or starting the app may take. */
        private const val LAUNCH_MS = 10_000L
        private const val INTERACTIVE_CHECK_MS = 500L
        private const val ROTATION_CHECK_MS = 250L

        /** WindowManager.DISPLAY_IME_POLICY_HIDE. */
        private const val DISPLAY_IME_POLICY_HIDE = 2

        // DisplayManager.VIRTUAL_DISPLAY_FLAG_* (some hidden).
        internal const val PUBLIC = 1
        internal const val OWN_CONTENT_ONLY = 1 shl 3
        internal const val SUPPORTS_TOUCH = 1 shl 6
        internal const val ROTATES_WITH_CONTENT = 1 shl 7
        internal const val DESTROY_CONTENT_ON_REMOVAL = 1 shl 8
        internal const val SHOW_SYSTEM_DECORATIONS = 1 shl 9
        internal const val TRUSTED = 1 shl 10
        internal const val OWN_DISPLAY_GROUP = 1 shl 11
        internal const val ALWAYS_UNLOCKED = 1 shl 12
        internal const val TOUCH_FEEDBACK_DISABLED = 1 shl 13
        internal const val OWN_FOCUS = 1 shl 14
        internal const val DEVICE_DISPLAY_GROUP = 1 shl 15

        /**
         * Virtual display flags for an app window on Android [sdk].
         *
         * [DEVICE_DISPLAY_GROUP] is only valid for a display owned by a
         * [VirtualDevice] ([virtualDevice] = true), which omits [OWN_DISPLAY_GROUP]
         * so it stays in the device's own group; a plain [DisplayManager] display
         * keeps [OWN_DISPLAY_GROUP] and leaves out [DEVICE_DISPLAY_GROUP].
         *
         * One that [keepsTasks] (its app came from the phone) has Android move what's on it to the
         * phone's screen when it goes, also when the helper is killed, instead of ending it.
         */
        internal fun displayFlags(sdk: Int, public: Boolean, virtualDevice: Boolean, keepsTasks: Boolean = false): Int {
            var flags = OWN_CONTENT_ONLY or SUPPORTS_TOUCH or ROTATES_WITH_CONTENT
            if (!keepsTasks) flags = flags or DESTROY_CONTENT_ON_REMOVAL
            if (public) flags = flags or PUBLIC
            if (sdk >= Build.VERSION_CODES.TIRAMISU) {
                flags = flags or TRUSTED or ALWAYS_UNLOCKED or TOUCH_FEEDBACK_DISABLED
                if (!virtualDevice) flags = flags or OWN_DISPLAY_GROUP
            }
            if (sdk >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                flags = flags or OWN_FOCUS
                if (virtualDevice) flags = flags or DEVICE_DISPLAY_GROUP
            }
            return flags
        }

        /** The desktop's display, by a name no app window's has. */
        internal const val DESKTOP_NAME = "NectarlinkDesktop"

        /**
         * Flags of the desktop's display on Android [sdk]: an app window's, with the phone's own
         * bars and home on it, and without turning to its apps, which are windows there.
         */
        internal fun desktopFlags(sdk: Int): Int =
            (displayFlags(sdk, public = true, virtualDevice = false) or SHOW_SYSTEM_DECORATIONS) and ROTATES_WITH_CONTENT.inv()

        private const val FLAG_NEW_TASK = 0x10000000
        private const val FLAG_MULTIPLE_TASK = 0x08000000
        private const val MIN_DPI = 72
        private const val MAX_DPI = 1000

        /**
         * Whether a size+density resize also forces the display's density: only
         * when the effective density changed, so size-only drags skip the
         * window manager check.
         */
        internal fun shouldForceDensityOnResize(previousDpi: Int, nextDpi: Int): Boolean =
            nextDpi != previousDpi

        /** [width] x [height] within the limit every other window has, or null when it is already. */
        internal fun withinUsualSize(width: Int, height: Int): Pair<Int, Int>? {
            val most = app.nectarlink.android.mirror.WindowShape.MAX_SIDE
            if (maxOf(width, height) <= most) return null
            return app.nectarlink.android.mirror.WindowShape.exact(width, height, most)
        }

        /**
         * Scales [dpi] down by the same ratio if the hardware encoder shrinks
         * [askedWidth] x [askedHeight] to [actualWidth] x [actualHeight].
         */
        internal fun encoderScaledDpi(
            askedWidth: Int,
            askedHeight: Int,
            actualWidth: Int,
            actualHeight: Int,
            dpi: Int,
        ): Int {
            val askedLong = maxOf(askedWidth, askedHeight)
            val actualLong = maxOf(actualWidth, actualHeight)
            if (askedLong <= 0 || actualLong <= 0 || actualLong >= askedLong) {
                return dpi.coerceIn(MIN_DPI, MAX_DPI)
            }
            return (dpi * actualLong.toDouble() / askedLong).roundToInt().coerceIn(MIN_DPI, MAX_DPI)
        }

        /**
         * Whether a window's density may be forced on [display]: only an app
         * window's own virtual display. A full screen mirror shows display 0,
         * the phone's own screen, and a display not made yet is -1.
         */
        fun mayForceDensity(fullScreen: Boolean, display: Int): Boolean = !fullScreen && display > 0

        /**
         * Whether a window's display has its forced density taken off as the
         * window ends: when the window forced one ([forced]), or when the
         * display is drawn at a [density] other than the [dpi] it was given,
         * one left on it by an earlier window of the same name that never got
         * to take it off. A window that never zoomed, on a display at its own
         * density, leaves the window manager alone (#1421).
         */
        fun resetDensityAtEnd(forced: Boolean, density: Int?, dpi: Int): Boolean =
            forced || (density != null && density != dpi)
    }
}

/**
 * A context for system services in the shell-side helper, which has no app
 * of its own: the system context, speaking as the shell package (scrcpy
 * does the same).
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi", "SoonBlockedPrivateApi", "BlockedPrivateApi")
internal class ShellContext private constructor(base: Context) : ContextWrapper(base) {
    override fun getPackageName(): String = SHELL
    override fun getOpPackageName(): String = SHELL
    override fun getApplicationContext(): Context = this

    @Suppress("NewApi")
    override fun getAttributionSource(): android.content.AttributionSource =
        android.content.AttributionSource.Builder(android.os.Process.SHELL_UID).setPackageName(SHELL).build()

    companion object {
        private const val SHELL = "com.android.shell"
        @Volatile private var instance: ShellContext? = null

        @Synchronized
        fun get(): ShellContext = instance ?: ShellContext(systemContext()).also { instance = it }

        private fun systemContext(): Context {
            if (Looper.getMainLooper() == null) {
                @Suppress("DEPRECATION")
                Looper.prepareMainLooper()
            }
            val type = Class.forName("android.app.ActivityThread")
            val constructor = type.getDeclaredConstructor().apply { isAccessible = true }
            val thread = constructor.newInstance()
            type.getDeclaredField("sCurrentActivityThread").apply { isAccessible = true }.set(null, thread)
            // Hidden-API rules are for apps; this runs in the shell's own process.
            runCatching { type.getDeclaredField("mSystemThread").apply { isAccessible = true }.setBoolean(thread, true) }
            fillConfigurationController(type, thread)
            return type.getDeclaredMethod("getSystemContext").invoke(thread) as Context
        }

        /**
         * A bare ActivityThread has no configuration controller (Android 13+). Samsung's
         * display sandboxing asks the thread for its configuration while the system context is
         * made, which then fails. Gives it a controller holding the default configuration.
         */
        private fun fillConfigurationController(type: Class<*>, thread: Any) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
            runCatching {
                val controllerType = Class.forName("android.app.ConfigurationController")
                val internal = Class.forName("android.app.ActivityThreadInternal")
                val controller = controllerType.getDeclaredConstructor(internal)
                    .apply { isAccessible = true }
                    .newInstance(thread)
                runCatching {
                    controllerType.getDeclaredField("mConfiguration").apply { isAccessible = true }
                        .set(controller, android.content.res.Configuration().apply { setToDefaults() })
                }
                type.getDeclaredField("mConfigurationController").apply { isAccessible = true }.set(thread, controller)
            }.onFailure { System.err.println("no configuration controller: $it") }
        }
    }
}

/** `IPowerManager.userActivity`, which the shell may call (DEVICE_POWER). */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi")
internal object UserActivity {
    private val power: Any? by lazy {
        runCatching {
            val binder = Class.forName("android.os.ServiceManager")
                .getMethod("getService", String::class.java)
                .invoke(null, "power") as android.os.IBinder
            Class.forName("android.os.IPowerManager\$Stub")
                .getMethod("asInterface", android.os.IBinder::class.java)
                .invoke(null, binder)
        }.onFailure { System.err.println("no power manager: $it") }.getOrNull()
    }

    /**
     * A call that counts as activity on [display] (false once Android refuses
     * it), or null if there is none. Before Android 12 activity is for the
     * whole device. The screen may still dim.
     */
    fun forDisplay(display: Int): (() -> Boolean)? = call(display, EVENT_OTHER, NO_CHANGE_LIGHTS)

    /**
     * Like [forDisplay], but as a touch: a dimmed screen lights up again, as
     * it would for a finger on it (#528). Like any activity, it doesn't wake
     * a screen that's asleep.
     */
    fun touchOn(display: Int): (() -> Boolean)? = call(display, EVENT_TOUCH, 0)

    private fun call(display: Int, event: Int, flags: Int): (() -> Boolean)? {
        val manager = power ?: return null
        val perDisplay = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
        val int = Int::class.javaPrimitiveType
        val long = Long::class.javaPrimitiveType
        val method = runCatching {
            if (perDisplay) {
                manager.javaClass.getMethod("userActivity", int, long, int, int)
            } else {
                manager.javaClass.getMethod("userActivity", long, int, int)
            }
        }.onFailure { System.err.println("no userActivity: $it") }.getOrNull() ?: return null
        return {
            val now = android.os.SystemClock.uptimeMillis()
            runCatching {
                if (perDisplay) {
                    method.invoke(manager, display, now, event, flags)
                } else {
                    method.invoke(manager, now, event, flags)
                }
            }.onFailure { System.err.println("user activity: $it") }.isSuccess
        }
    }

    /**
     * Whether [display] (its power group) is interactive, for Android 14+'s
     * per-display interactivity; null where there's no such call.
     */
    fun interactiveDisplay(display: Int): (() -> Boolean?)? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return null
        val manager = power ?: return null
        val method = runCatching { manager.javaClass.getMethod("isDisplayInteractive", Int::class.javaPrimitiveType) }
            .getOrNull() ?: return null
        return { runCatching { method.invoke(manager, display) as? Boolean }.getOrNull() }
    }

    /** A call answering whether the phone is interactive (null: it can't say), or null if there is none. */
    fun interactive(): (() -> Boolean?)? {
        val manager = power ?: return null
        val method = runCatching { manager.javaClass.getMethod("isInteractive") }
            .onFailure { System.err.println("no isInteractive: $it") }.getOrNull() ?: return null
        return { runCatching { method.invoke(manager) as? Boolean }.getOrNull() }
    }

    /** PowerManager.USER_ACTIVITY_EVENT_OTHER. */
    private const val EVENT_OTHER = 0

    /** PowerManager.USER_ACTIVITY_EVENT_TOUCH. */
    private const val EVENT_TOUCH = 2

    /** PowerManager.USER_ACTIVITY_FLAG_NO_CHANGE_LIGHTS: the screen may still dim. */
    private const val NO_CHANGE_LIGHTS = 1
}
