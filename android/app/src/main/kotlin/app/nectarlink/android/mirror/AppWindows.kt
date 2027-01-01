// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.KeyguardManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.os.Build
import android.os.SystemClock
import android.util.Log
import android.view.Display
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.nectarlink.android.R
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.core.PhoneDisplay
import app.nectarlink.android.elevated.AppDisplay
import app.nectarlink.android.elevated.DesktopMode
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.ElevatedDisplayStream
import app.nectarlink.android.elevated.HelperApps
import app.nectarlink.android.elevated.WheelAsFinger
import app.nectarlink.core.AppIconKey
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.MirrorOptions
import app.nectarlink.core.MirrorSendResult
import app.nectarlink.core.MirrorStream
import app.nectarlink.core.PhoneApp
import app.nectarlink.core.PhoneAppIcon
import app.nectarlink.core.TouchPhase
import app.nectarlink.core.VideoPacketKind
import app.nectarlink.core.mirrorConfig
import app.nectarlink.services.client.NectarlinkServiceContract
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.EOFException
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.math.roundToInt

/**
 * How many app windows the phone runs at once: each takes a video encoder and one of the Elevated
 * helper's places (`HelperDoor.MAX_SERVED`), which its sound, app list and pictures need too.
 */
internal object WindowLimit {
    const val PER_PC = 10
    const val IN_ALL = 12

    /** Whether [window] (a PC and its session) may open beside [open]; one that takes the place of its own session always may. */
    fun allows(open: Collection<Pair<String, UInt>>, window: Pair<String, UInt>): Boolean {
        val others = open.filter { it != window }
        return others.size < IN_ALL && others.count { it.first == window.first } < PER_PC
    }
}

/**
 * Phone apps in windows of their own on a PC (Elevated): each runs on a
 * display the shell-side helper makes for it, whose video goes to the PC
 * as a mirroring session of its own. A notification says so while any are
 * open, with a button to close them.
 */
class AppWindows(
    context: Context,
    private val scope: CoroutineScope,
    /** Opens a video stream to a PC for its window (`pc`, `session`, and its number, [endedBy]). */
    private val open: suspend (String, UInt, ULong?) -> MirrorStream,
    /** Tells a PC why its window (`pc`, `session`, number) ended (`mirror.stop` with a reason). */
    private val ended: suspend (String, UInt, ULong?, String) -> Unit,
    /** A PC's name. */
    private val nameOf: (String) -> String,
) {
    private val context = context.applicationContext

    private inner class Window(
        val pc: String,
        val session: UInt,
        @Volatile var socket: ElevatedDisplayStream,
        @Volatile var width: Int,
        @Volatile var height: Int,
        val dpi: Int,
        val maxSize: Int,
        val pkg: String,
        val userId: Int,
    ) {
        /** What its PC sees in it. */
        val view = LostViews.View(session, pkg, userId)

        /** The stops until this one began to open ([ShareStops]). */
        @Volatile var stops = ShareStops.count(pc, ScreenYes.Sight.APP_WINDOWS)

        /** The display's active density, starting at the phone-derived [dpi]. */
        @Volatile var currentDpi: Int = dpi

        /** The size last asked for: the helper's word on an older one may still be on its way. */
        @Volatile var asked: Pair<Int, Int> = width to height
        @Volatile var display: Int = -1
        /** It's being closed from here: its helper's end isn't news for the PC ([close]). */
        @Volatile var closing = false
        /** Whether a picture has gone to the PC yet. */
        @Volatile var shown = false
        /** What its PC asked for, and the helper that runs it when that ends with the cable ([CableReturn]). */
        @Volatile var options: MirrorOptions? = null
        @Volatile var cableHelper: Long? = null
        /** Its helper went with the cable, and no picture has come from another yet. */
        @Volatile var away = false
        /** Ends the window when its last return shows nothing ([watchReturn]). */
        @Volatile var returnWatch: Job? = null
        /** Why the window ended, when the phone says so rather than its helper. */
        @Volatile var endReason: String? = null
        /** Notifications clicked on the PC (their keys), to open here in turn (#879). */
        val notifications = Channel<String>(Channel.BUFFERED)
        /** Whether [notifications] are opened yet: from the first picture ([forward]'s thread only). */
        var opensNotifications = false
        /** The phone's desktop rather than one app. */
        val isDesktop = pkg == DesktopMode.APP
        /** On the desktop: whether the PC's mouse holds a button down. */
        @Volatile var mouseHeld = false
        /** Its desktop runs on with the apps on it, and nobody sees it, until its PC is back ([keep]). */
        @Volatile var kept = false
        /** Ends it when that takes too long. */
        @Volatile var keeping: Job? = null
        /** The stream to its PC, back again: [forward] goes on in it. */
        val next = AtomicReference<MirrorStream?>()
        /** The size of the picture as the helper last said it. */
        @Volatile var encoded: Pair<Int, Int>? = null
        private var read: Pair<ElevatedDisplayStream, DataInputStream>? = null

        /** What its helper sends, the same one for as long as that's the same helper ([forward]'s thread only). */
        fun input(): DataInputStream {
            val from = socket
            read?.takeIf { it.first === from }?.let { return it.second }
            return DataInputStream(from.inputStream.buffered(1 shl 16)).also { read = from to it }
        }
        /** Not a game's: a finger there steers. */
        val scrollsAsFinger by lazy { !WheelAsFinger.isGame(context, pkg) }
    }

    private val windows = ConcurrentHashMap<Pair<String, UInt>, Window>()

    /** The windows on their way into [windows]: Close all is for their PCs too. */
    private val opening = ConcurrentHashMap.newKeySet<Pair<String, UInt>>()

    /**
     * Starts an app on a display the helper makes for it, but with `unlessInFront` not while the
     * phone's own screen shows it. Tests put their own here.
     */
    internal var launch: (
        pkg: String,
        size: Triple<Int, Int, Int>,
        options: MirrorOptions,
        userId: Int,
        unlessInFront: Boolean,
    ) -> ElevatedDisplayStream? =
        { pkg, (width, height, dpi), options, userId, unlessInFront ->
            Elevated.openApp(
                pkg, width, height, dpi, options.bitrate.toInt(), options.fps.toInt(),
                userId = userId, continues = options.continueOpen, unlessInFront = unlessInFront,
            )
        }

    /** What each PC asks of the phone while its windows are open: (stay awake, screen off). */
    private val power = HashMap<String, Pair<Boolean, Boolean>>()
    private val powerLock = Any()

    /** Rate-limit for locked-screen clipboard fallback warnings. */
    private val warnLock = Any()
    private var lastLockedPasteWarnKey: Pair<Int, String>? = null
    private var lastLockedPasteWarnMs = 0L

    init {
        instance = this
    }

    /** Whether [pc] has an app window open that nobody here has stopped. */
    fun hasOpen(pc: String): Boolean {
        val stops = ShareStops.count(pc, ScreenYes.Sight.APP_WINDOWS)
        return windows.values.any { it.pc == pc && it.stops == stops && !it.kept }
    }

    /** Whether [pc] has [view] open that nobody here has stopped. */
    internal fun shows(pc: String, view: LostViews.View): Boolean =
        windows[pc to view.session]?.let { it.view == view && it.stops == ShareStops.count(pc, ScreenYes.Sight.APP_WINDOWS) } == true

    /** [window]'s PC closed it, or the connection to that is gone, which looks the same here ([LostViews]). */
    private fun lost(window: Window) {
        if (window.shown) LostViews.add(window.pc, window.view, window.stops)
    }

    /** Whether [options]' app may open in a window at all, before anyone is asked. */
    fun mayOpen(options: MirrorOptions): Boolean {
        val pkg = options.app ?: return false
        return pkg != context.packageName && !BankingPause.isPaused(context) && pkg !in BankingPause.apps(context)
    }

    /**
     * Runs the PC's app on a display of its own and streams it; false if it can't, or if it was
     * stopped here meanwhile: [stops] are those until the PC was found to be allowed. With
     * [unlessInFront] not while the phone's own screen shows the app.
     */
    fun open(pc: String, options: MirrorOptions, stops: Int, unlessInFront: Boolean = false): Boolean {
        val key = pc to options.session
        opening += key
        return try {
            start(pc, options, stops, unlessInFront)
        } finally {
            opening -= key
        }
    }

    private fun start(pc: String, options: MirrorOptions, stops: Int, unlessInFront: Boolean): Boolean {
        fun stopped() = ShareStops.count(pc, ScreenYes.Sight.APP_WINDOWS) != stops
        if (stopped()) return false
        val pkg = options.app ?: return false
        if (!mayOpen(options)) return false
        if (!WindowLimit.allows(windows.keys, pc to options.session)) {
            Log.i(TAG, "no room for another app window (${windows.size} open)")
            return false
        }
        if (pkg == DesktopMode.APP) {
            windows[pc to options.session]?.takeIf { it.isDesktop && it.shown }?.let { return takeUp(it, options, stops) }
            // The apps went with the one from before: its PC says so, rather than show an empty one.
            if (options.noPrompt) return false
            // One from before its PC's app started again.
            windows.values.filter { it.pc == pc && it.kept }.forEach(::close)
        }
        val userId = options.appUser?.toInt() ?: 0
        if (!inProfile(pkg, userId)) return false
        val maxSize = WindowShape.maxSize(options.maxSize.coerceAtMost(WindowShape.PHONE_SIZE.toUInt()).toInt())
        val size = if (pkg == DesktopMode.APP) DesktopMode.firstSize(maxSize) else size(maxSize)
        val (width, height, dpi) = size
        // The phone stays as it is: the helper gives the window a display
        // that runs while the phone sleeps, or wakes the phone when it
        // can't (see AppDisplay.createDisplay).
        val cableHelper = CableReturn.cableHelper()
        val socket = launch(pkg, size, options, userId, unlessInFront) ?: return false
        val window = Window(pc, options.session, socket, width, height, dpi, maxSize, pkg, userId)
        window.stops = stops
        window.options = options
        window.cableHelper = cableHelper
        // Opened from a notification on the PC: its screen opens once the app is there.
        options.notificationKey?.let { window.notifications.trySend(it) }
        val previous = synchronized(powerLock) {
            // Several may have opened at once since the look above.
            if (!WindowLimit.allows(windows.keys, pc to options.session)) {
                runCatching { socket.close() }
                return false
            }
            // Additional windows inherit the PC's live power setting.
            power.putIfAbsent(pc, options.stayAwake to options.screenOff)
            val replaced = windows.put(pc to options.session, window)
            applyPower()
            replaced
        }
        previous?.let(::close)
        // A pause or a stop may have closed all windows while the helper was opening this one.
        if (BankingPause.isPaused(context) || stopped()) {
            close(window)
            return false
        }
        updateNotification()
        if (locked()) watchLockedStart(window)
        scope.launch(Dispatchers.IO) {
            val stream = runCatching { open(pc, options.session, options.run) }.getOrElse {
                Log.w(TAG, "can't stream an app window", it)
                close(window)
                return@launch
            }
            Thread({ forward(window, stream) }, "app-window").start()
        }
        return true
    }

    /** Whether the helper runs [pkg] for the profile [userId]: only the owner's own, as it lists them. */
    private fun inProfile(pkg: String, userId: Int): Boolean {
        if (userId == 0) return true
        if (userId !in 0..MAX_APP_USER || !Elevated.supportsAppProfiles) return false
        val gen = Elevated.helperGeneration
        val allowlist = lastListedSecondary?.takeIf { it.first == gen }?.second ?: run {
            list(context)
            lastListedSecondary?.takeIf { it.first == Elevated.helperGeneration }?.second.orEmpty()
        }
        return (pkg to userId) in allowlist
    }

    /** Whether nobody has closed [window]. One that's being closed ends its helper first and leaves [windows] after. */
    private fun isOpen(window: Window): Boolean =
        !window.closing && windows[window.pc to window.session] === window

    /** The helper's packets to the PC, until either side closes, or the cable took the helper and no other comes. */
    private fun forward(window: Window, first: MirrorStream) {
        var stream = first
        var reason: String? = null
        try {
            var goesOn = false
            while (true) {
                val end = pass(window, stream, goesOn)
                reason = end.reason
                if (reason != null || window.endReason != null) break
                if (!end.byHelper) {
                    lost(window)
                    stream = keep(window, stream) ?: break
                    goesOn = true
                } else if (window.isDesktop) {
                    // Another helper would only make an empty one.
                    if (window.shown && isOpen(window)) window.endReason = DesktopMode.CLOSED
                    break
                } else if (!comesBack(window)) {
                    break
                }
            }
        } finally {
            // Said before the stream ends, so the PC has it when the window does,
            // but a stalled link doesn't hold the window open waiting for it.
            val why = reason ?: window.endReason
            // One that came back by itself and has nothing to show ends at once: its PC would wait for a picture.
            val nothing = window.options?.noPrompt == true && !window.shown && isOpen(window)
            if (why != null || nothing) sayBriefly { ended(window.pc, window.session, window.options?.run, why.orEmpty()) }
            stream.end()
            close(window)
            window.next.getAndSet(null)?.end()
        }
    }

    /**
     * The stream to [window]'s PC is over. A desktop that it saw runs on for as long as the PC may
     * come back to it by itself ([LostViews]), as its apps would close with it. The stream to go on
     * in, or null when it ended: closed on either side, not allowed any more, or nobody came.
     */
    private fun keep(window: Window, seen: MirrorStream): MirrorStream? {
        if (!window.isDesktop || !window.shown) return null
        seen.end()
        synchronized(powerLock) {
            if (windows[window.pc to window.session] !== window) return null
            window.kept = true
            window.mouseHeld = false
            applyPower()
            if (seesNone(window.pc)) ScreenYes.ended(window.pc, ScreenYes.Sight.APP_WINDOWS)
            window.keeping = scope.launch(Dispatchers.IO) {
                while (true) {
                    val stops = ShareStops.made.value
                    if (!LostViews.comesBack(context, window.pc, window.view, open = false)) break
                    // The time and a pause are looked at now and then. A stop ends it at once.
                    withTimeoutOrNull(keepLookMs) { ShareStops.made.first { it != stops } }
                }
                if (window.kept) close(window)
            }
        }
        Log.i(TAG, "the desktop's PC is gone; its apps wait for it")
        try {
            val input = window.input()
            while (true) {
                window.next.getAndSet(null)?.let {
                    synchronized(powerLock) {
                        window.keeping?.cancel()
                        window.kept = false
                        window.options?.let { asked -> power.putIfAbsent(window.pc, asked.stayAwake to asked.screenOff) }
                        applyPower()
                    }
                    return it
                }
                // Read all the same: the helper would stand still, and show old pictures first.
                val length = input.readInt()
                if (length < 9 || length > MAX_PACKET) return null
                val kind = input.readUnsignedByte()
                input.readLong()
                val data = ByteArray(length - 9).also { input.readFully(it) }
                if (kind == AppDisplay.KIND_CONFIG) sized(window, data)
            }
        } catch (_: java.io.IOException) {
            return null
        }
    }

    /** How often a desktop that waits looks whether it still may. Tests set a shorter time. */
    internal var keepLookMs = 1_000L

    /** Whether [pc] sees none of its windows now. */
    private fun seesNone(pc: String) = windows.values.none { it.pc == pc && !it.kept }

    /**
     * [window]'s PC is back and goes on with the desktop it had, which may not have noticed yet that
     * the connection was lost.
     */
    private fun takeUp(window: Window, options: MirrorOptions, stops: Int): Boolean {
        window.stops = stops
        window.options = options
        scope.launch(Dispatchers.IO) {
            val stream = runCatching { open(window.pc, window.session, options.run) }.getOrElse {
                Log.w(TAG, "can't stream the desktop again", it)
                return@launch
            }
            window.next.getAndSet(stream)?.end()
            if (windows[window.pc to window.session] === window) {
                // Wakes [forward], which may wait for a picture.
                keyframe(window)
            } else {
                window.next.getAndSet(null)?.end()
                runCatching { ended(window.pc, window.session, options.run, DesktopMode.CLOSED) }
            }
        }
        return true
    }

    /**
     * [window]'s helper is gone. When it went with the cable, the app opens again through the
     * next one, for the same window on the PC, unless somebody closed that meanwhile.
     */
    private fun comesBack(window: Window): Boolean {
        val helper = window.cableHelper ?: return false
        val options = window.options ?: return false
        if (!window.shown) return false
        window.display = -1
        // The return before this one is over: its time doesn't count for this wait.
        window.returnWatch?.cancel()
        window.away = true
        val wanted = {
            windows[window.pc to window.session] === window &&
                CableReturn.allowed(context, window.pc, ScreenYes.Sight.APP_WINDOWS, window.stops)
        }
        if (!CableReturn.comesBack(helper, NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY, wanted)) return false
        if (!mayOpen(options) || !inProfile(window.pkg, window.userId)) return false
        val (width, height) = window.asked
        val dpi = window.currentDpi
        val cableHelper = CableReturn.cableHelper()
        // Whoever pulled the cable may have the app in front on the phone by now: it stays with them,
        // and the PC's window closes. A phone nobody uses only has it there still.
        val inUse = !PhoneScreenShare.locked(context)
        val socket = launch(window.pkg, Triple(width, height, dpi), options, window.userId, inUse) ?: return false
        val taken = synchronized(powerLock) {
            wanted().also { if (it) window.socket = socket }
        }
        if (!taken) {
            runCatching { socket.close() }
            return false
        }
        window.cableHelper = cableHelper
        // The PC's window changed its size while the app was opening.
        val (nowW, nowH) = window.asked
        if (nowW != width || nowH != height || window.currentDpi != dpi) socket.resize(nowW, nowH, window.currentDpi)
        watchReturn(window)
        Log.i(TAG, "an app window goes on without the cable")
        return true
    }

    /** How long an app may take to show again. Tests set a shorter one. */
    internal var returnWaitMs = LOCKED_START_WAIT_MS

    /** An app that doesn't come up again, as on a phone locked meanwhile, doesn't leave its last picture standing. */
    private fun watchReturn(window: Window) {
        window.returnWatch = scope.launch(Dispatchers.IO) {
            delay(returnWaitMs)
            if (!window.away || windows[window.pc to window.session] !== window) return@launch
            if (locked()) window.endReason = lockedReason(window)
            close(window)
        }
    }

    /** How [pass] ended: the helper's stream did ([byHelper]), or the PC's; [reason] is the helper's word on it. */
    private class PassEnd(val byHelper: Boolean, val reason: String?)

    /** The helper's word on [window]'s picture, a config packet's [data]. */
    private fun sized(window: Window, data: ByteArray): Pair<Int, Int> {
        val fields = java.nio.ByteBuffer.wrap(data)
        val size = fields.int to fields.int
        window.width = size.first
        window.height = size.second
        window.display = fields.int
        window.encoded = size
        return size
    }

    /**
     * Passes on what [window]'s helper sends now, until that or the PC's stream ends, or another
     * stream to the PC is there. One that [goesOn] starts with the format and a keyframe.
     */
    private fun pass(window: Window, stream: MirrorStream, goesOn: Boolean): PassEnd {
        var reason: String? = null
        var starts = goesOn
        try {
            val input = window.input()
            if (goesOn) {
                window.encoded?.let { (w, h) ->
                    stream.send(VideoPacketKind.CONFIG, 0u, mirrorConfig(w.toUInt(), h.toUInt(), window.session))
                }
                keyframe(window)
            }
            while (true) {
                if (window.next.get() != null) return PassEnd(byHelper = false, reason)
                val length = input.readInt()
                if (length < 9 || length > MAX_PACKET) return PassEnd(byHelper = false, reason)
                val kind = input.readUnsignedByte()
                val time = input.readLong().toULong()
                val data = ByteArray(length - 9).also { input.readFully(it) }
                val result = when (kind) {
                    AppDisplay.KIND_CONFIG -> {
                        val (w, h) = sized(window, data)
                        stream.send(VideoPacketKind.CONFIG, 0u, mirrorConfig(w.toUInt(), h.toUInt(), window.session))
                    }
                    AppDisplay.KIND_KEYFRAME -> {
                        window.away = false
                        if (!window.shown || starts) shown(window)
                        starts = false
                        openNotifications(window)
                        stream.send(VideoPacketKind.KEYFRAME, time, data)
                    }
                    AppDisplay.KIND_FRAME -> {
                        if (starts) {
                            keyframe(window)
                            continue
                        }
                        if (!window.shown) shown(window)
                        openNotifications(window)
                        stream.send(VideoPacketKind.FRAME, time, data)
                    }
                    AppDisplay.KIND_END -> {
                        val said = data.toString(Charsets.UTF_8).trim().takeIf { it.isNotEmpty() }
                        // An empty desktop on a locked phone is empty because of the lock.
                        reason = if (window.isDesktop && said == DesktopMode.NO_HOME && locked()) DesktopMode.LOCKED else said
                        continue
                    }
                    else -> continue
                }
                when (result) {
                    MirrorSendResult.CLOSED -> return PassEnd(byHelper = false, reason)
                    MirrorSendResult.NEED_KEYFRAME, MirrorSendResult.DROPPED -> keyframe(window)
                    MirrorSendResult.QUEUED -> StreamPower.used(context)
                }
            }
        } catch (_: EOFException) {
        } catch (e: java.io.IOException) {
            Log.d(TAG, "an app window ended", e)
        }
        return PassEnd(byHelper = true, reason)
    }

    /**
     * A window opened while the phone is locked: Android may not start its
     * app until the phone is unlocked (#1221). When nothing has shown by the
     * time the PC would give up on it and the phone is still locked, the
     * window ends saying to unlock the phone, rather than only that the app
     * didn't open. The lock screen stays as it is.
     */
    private fun watchLockedStart(window: Window) {
        scope.launch(Dispatchers.IO) {
            delay(LOCKED_START_WAIT_MS)
            if (window.shown || windows[window.pc to window.session] !== window || !locked()) return@launch
            Log.i(TAG, "an app window didn't start while the phone was locked")
            window.endReason = lockedReason(window)
            close(window)
        }
    }

    /** Why nothing shows on a locked phone: a desktop's PC has its own words for it. */
    private fun lockedReason(window: Window): String =
        if (window.isDesktop) DesktopMode.LOCKED else context.getString(R.string.app_window_locked)

    private fun locked(): Boolean = context.getSystemService(KeyguardManager::class.java)?.isKeyguardLocked == true

    /**
     * Opens the window's clicked notifications from its first picture on,
     * once the helper has started the app on its display: the screen opens
     * in the app's task there, and Android lets the app start screens on a
     * private display only once it runs on it.
     */
    private fun openNotifications(window: Window) {
        if (window.opensNotifications || window.display <= 0) return
        window.opensNotifications = true
        scope.launch(Dispatchers.IO) {
            for (key in window.notifications) {
                // It opens on the app's next display when this one went with the cable.
                while (window.away && windows[window.pc to window.session] === window) delay(AWAY_LOOK_MS)
                NotificationDeepLink.open(context, window.pkg, window.userId, key, window.display)
            }
        }
    }

    /** The PC clicked a notification (its [key]) of the app in its open window. */
    fun openNotification(pc: String, session: UInt, key: String) {
        windows[pc to session]?.notifications?.trySend(key)
    }

    /** Whether [pc]'s window [session] began after its number [run]. */
    fun outlives(pc: String, session: UInt, run: ULong): Boolean =
        windows[pc to session]?.let { !endedBy(it.options?.run, run) } == true

    /**
     * The PC closed a window: the one with number [run], if it said that, or an earlier one ([endedBy]).
     * Without a number it's a lost connection too, through which a desktop runs on ([keep]).
     */
    fun close(pc: String, session: UInt, run: ULong? = null) {
        windows[pc to session]?.takeIf { endedBy(it.options?.run, run) }?.let {
            lost(it)
            // Its stream ended already. This has [forward] see that, also when nothing moves.
            if (run == null && it.isDesktop && it.shown) keyframe(it) else close(it)
        }
    }

    /** Its first picture is there: from now on [window]'s PC sees it. */
    private fun shown(window: Window) {
        window.shown = true
        synchronized(powerLock) {
            if (windows[window.pc to window.session] !== window) return
            ScreenYes.sees(window.pc, ScreenYes.Sight.APP_WINDOWS)
        }
        updateNotification()
    }

    private fun close(window: Window) {
        window.closing = true
        window.notifications.cancel()
        window.keeping?.cancel()
        val socket = window.socket
        runCatching { socket.close() }
        val removed = synchronized(powerLock) {
            if (!windows.remove(window.pc to window.session, window)) return@synchronized false
            applyPower()
            if (seesNone(window.pc)) ScreenYes.ended(window.pc, ScreenYes.Sight.APP_WINDOWS)
            true
        }
        // It came back just then ([comesBack]).
        window.socket.takeIf { it !== socket }?.let { runCatching { it.close() } }
        if (removed) updateNotification()
    }

    fun closeAll() {
        windows.values.toList().forEach(::close)
    }

    fun keyframe(pc: String, session: UInt) {
        windows[pc to session]?.let(::keyframe)
    }

    private fun keyframe(window: Window) {
        window.socket.requestKeyframe()
    }

    /**
     * The PC resized an app window: its own size, fit to encoder limits, so
     * the picture fills a window of any shape. When [dpi] is set, it controls
     * the display density (scaled down with [window.maxSize] if capped);
     * otherwise the window's initial phone density is scaled by [zoom].
     */
    fun resize(pc: String, session: UInt, width: Int, height: Int, zoom: Int, dpi: Int? = null) {
        val window = windows[pc to session] ?: return
        val (newW, newH) = WindowShape.unchanged(width, height, window.width to window.height, window.asked)
            ?: WindowShape.exact(width, height, window.maxSize)
        val newDpi = WindowShape.resizeDpi(width, height, window.maxSize, dpi, window.dpi, zoom)
        if (window.asked == newW to newH && newDpi == window.currentDpi) return
        window.asked = newW to newH
        window.width = newW
        window.height = newH
        window.currentDpi = newDpi
        window.socket.resize(newW, newH, newDpi)
    }

    /** The display a PC's window runs on, once it has one. */
    fun displayOf(pc: String, session: UInt): Int? = windows[pc to session]?.takeIf { !it.kept }?.display?.takeIf { it >= 0 }

    /** The PC's mouse and keyboard on a window. */
    fun input(pc: String, session: UInt, event: MirrorInputEvent) {
        val window = windows[pc to session] ?: return
        if (window.display < 0 || window.kept) return
        if (window.isDesktop) {
            // Letting a button go is when Android clicks, however long it was held.
            if (PcInput.presses(event) || window.mouseHeld) PcInput.tappedOnDesktop(pc)
            if (event is MirrorInputEvent.Mouse) window.mouseHeld = event.buttons.toInt() != 0
        }
        if (event is MirrorInputEvent.Text) {
            handleTextInput(window, event)
            return
        }
        val finger = if (event is MirrorInputEvent.Scroll && window.scrollsAsFinger && WheelAsFinger.isOn(context)) {
            window.currentDpi / 160f
        } else {
            null
        }
        Elevated.handleOn(window.display, window.width.toFloat(), window.height.toFloat(), event, finger)
        if (event is MirrorInputEvent.Key || (event is MirrorInputEvent.Touch && event.action == TouchPhase.DOWN) ||
            (event is MirrorInputEvent.Mouse && event.buttons.toInt() != 0)
        ) {
            InputService.forgetTyping()
        }
    }

    /** Routes text typed or pasted into an app window (#1586). */
    private fun handleTextInput(window: Window, event: MirrorInputEvent.Text) {
        val text = event.text
        if (text.isEmpty()) return
        val display = window.display
        val assistRunning = InputService.running
        val displayFocusSupported = PcTyping.supportsDisplayFocus(display, Build.VERSION.SDK_INT)
        val phoneLocked = locked()
        when (PcTyping.appWindowRoute(text, assistRunning, displayFocusSupported, phoneLocked)) {
            PcTyping.AppWindowTextRoute.IGNORE -> Unit
            PcTyping.AppWindowTextRoute.ENTER -> {
                Elevated.handleOn(display, window.width.toFloat(), window.height.toFloat(), event)
                InputService.forgetTyping()
            }
            PcTyping.AppWindowTextRoute.TYPE_KEYS -> {
                if (PcTyping.isSinglePrintableAscii(text)) {
                    Elevated.handleOn(display, window.width.toFloat(), window.height.toFloat(), event)
                } else {
                    Elevated.typeTextOn(display, text)
                }
                InputService.forgetTyping()
            }
            PcTyping.AppWindowTextRoute.ASSIST_FIRST -> {
                InputService.typeOnOr(display, text) { result ->
                    if (windows[window.pc to window.session] !== window || window.display != display) return@typeOnOr
                    fallbackTextInput(window, display, event, assistReasonFor(result))
                }
            }
            PcTyping.AppWindowTextRoute.PASTE -> {
                Elevated.handleOn(display, window.width.toFloat(), window.height.toFloat(), event)
                InputService.forgetTyping()
            }
            PcTyping.AppWindowTextRoute.PASTE_LOCKED_WARN -> {
                val reason = when {
                    !assistRunning -> "off"
                    display <= Display.DEFAULT_DISPLAY -> "display0"
                    else -> "sdk<30"
                }
                warnLockedPaste(display, assistReason = reason, text = text)
                Elevated.handleOn(display, window.width.toFloat(), window.height.toFloat(), event)
                InputService.forgetTyping()
            }
        }
    }

    private fun fallbackTextInput(
        window: Window,
        display: Int,
        event: MirrorInputEvent.Text,
        assistReason: String,
    ) {
        val text = event.text
        when (PcTyping.appWindowFallback(text, locked())) {
            PcTyping.AppWindowFallback.TYPE_KEYS -> Elevated.typeTextOn(display, text)
            PcTyping.AppWindowFallback.PASTE ->
                Elevated.handleOn(display, window.width.toFloat(), window.height.toFloat(), event)
            PcTyping.AppWindowFallback.PASTE_LOCKED_WARN -> {
                warnLockedPaste(display, assistReason = assistReason, text = text)
                Elevated.handleOn(display, window.width.toFloat(), window.height.toFloat(), event)
            }
        }
    }

    private fun assistReasonFor(result: InputService.DisplayTypeResult): String = when (result) {
        InputService.DisplayTypeResult.WRITTEN -> "ok"
        InputService.DisplayTypeResult.NO_FIELD -> "no_field"
        InputService.DisplayTypeResult.REFUSED -> "refused"
        InputService.DisplayTypeResult.UNAVAILABLE -> "off"
    }

    /** Logs why app-window text had to fall back to clipboard paste while locked (no user text). */
    private fun warnLockedPaste(display: Int, assistReason: String, text: String) {
        val now = SystemClock.uptimeMillis()
        val key = display to assistReason
        synchronized(warnLock) {
            if (key == lastLockedPasteWarnKey && now - lastLockedPasteWarnMs < LOCKED_PASTE_WARN_MS) return
            lastLockedPasteWarnKey = key
            lastLockedPasteWarnMs = now
        }
        val kind = PcTyping.lockedFallbackKind(text)
        Log.w(
            TAG,
            "app window text fell back to clipboard paste while phone is locked " +
                "(display=$display, assist=$assistReason, kind=$kind); " +
                "Android blocks clipboard reads while locked",
        )
    }

    /** The phone's screen, in pixels. */
    private fun screen(): Pair<Int, Int> = PhoneDisplay.size(context)

    /** The phone's screen shape scaled to fit [maxSize] (see [WindowShape]), upright, and its density likewise. */
    private fun size(maxSize: Int): Triple<Int, Int, Int> {
        val (w, h) = screen()
        WindowShape.phoneOwn(maxSize, w, h, context.resources.displayMetrics.densityDpi)?.let { return it }
        val (shortSide, longSide) = minOf(w, h) to maxOf(w, h)
        val (fitW, fitH) = WindowShape.fit(shortSide, longSide, maxSize.coerceAtLeast(320), w, h)
        val scale = fitH.toFloat() / longSide
        val dpi = (context.resources.displayMetrics.densityDpi * scale).roundToInt().coerceIn(120, 640)
        return Triple(fitW, fitH, dpi)
    }

    /** The PC turned keeping the phone awake, or its screen off, on or off. */
    fun setPower(pc: String, stayAwake: Boolean, screenOff: Boolean) {
        synchronized(powerLock) {
            if (pc !in power) return
            power[pc] = stayAwake to screenOff
            applyPower()
        }
    }

    /** The PCs whose app windows have the phone's screen turned off (#1424). */
    fun darkFor(): Set<String> = synchronized(powerLock) {
        val open = windows.values.filter { !it.kept }.map { it.pc }.toSet()
        power.filter { (pc, want) -> want.second && pc in open }.keys.toSet()
    }

    /**
     * The phone's screen was lit on the phone (#1424): app windows of [only]
     * (any PC when null) no longer turn it off, until their PC asks again.
     * The PCs they turned it off for.
     */
    fun screenLitHere(only: String?): Set<String> = synchronized(powerLock) {
        val lit = darkFor().filter { only == null || it == only }.toSet()
        if (lit.isEmpty()) return@synchronized lit
        for (pc in lit) power[pc]?.let { (awake, _) -> power[pc] = awake to false }
        applyPower()
        lit
    }

    private fun applyPower() {
        val open = windows.values.filter { !it.kept }.map { it.pc }.toSet()
        power.keys.retainAll(open)
        val wants = power.values
        StreamPower.set(
            context,
            StreamPower.APPS,
            streaming = open.isNotEmpty(),
            stayAwake = wants.any { (awake, off) -> appWindowNeedsScreenWakeLock(Build.VERSION.SDK_INT, awake, off) },
            screenOff = wants.any { it.second },
        )
    }

    /** Since when app windows are open, and whether their notification came up loud ([ScreenNotice]). */
    private var openSince = 0L
    private var loud = false

    @Synchronized
    private fun updateNotification() {
        val manager = NotificationManagerCompat.from(context)
        if (windows.isEmpty()) {
            manager.cancel(NOTIFICATION_ID)
            openSince = 0L
            loud = false
            return
        }
        if (openSince == 0L) openSince = System.currentTimeMillis()
        val allowed = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        if (!allowed) return
        MirrorService.createChannel(context)
        val ids = windows.values.map { it.pc }.distinct()
        val first = ScreenNotice.firstToday(context, windows.values.filter { it.shown }.map { it.pc })
        loud = loud || first
        val pcs = ids.map(nameOf).filter { it.isNotEmpty() }
        val closeAll = PendingIntent.getBroadcast(
            context, 0, Intent(context, CloseReceiver::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = ScreenNotice.builder(context, loud, openSince)
            // Another window of a PC that was noticed already isn't news, also after a swipe.
            .setSilent(!first)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(
                context.resources.getQuantityString(R.plurals.app_windows_title, windows.size, windows.size),
            )
            .setContentText(
                context.getString(R.string.app_windows_text, pcs.joinToString().ifEmpty { context.getString(R.string.your_pc) }),
            )
            .setOngoing(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, context.getString(R.string.action_close_all), closeAll)
            .build()
        try {
            manager.notify(NOTIFICATION_ID, notification)
        } catch (e: SecurityException) {
            Log.i(TAG, "can't say the app windows are open", e)
        }
    }

    /** The notification's Close all. */
    class CloseReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // For a PC that asks, one Allow was for both, so this ends its mirror too.
            val pcs = instance?.run { windows.keys + opening }.orEmpty().map { it.first }.toSet()
            pcs.forEach(ScreenYes::takeBack)
            ShareStops.stop(ScreenYes.Sight.APP_WINDOWS)
            pcs.filter { MirrorAsk.asks(context, it) }.forEach { ShareStops.stop(ScreenYes.Sight.SCREEN, it) }
            instance?.closeAll()
            if (MirrorService.sharesScreenWith()?.let { it in pcs && MirrorAsk.asks(context, it) } == true) MirrorService.stopCurrent()
        }
    }

    companion object {
        private const val TAG = "AppWindows"
        private const val NOTIFICATION_ID = 10
        /**
         * How long a window opened on a locked phone has to show something
         * before it ends asking for the phone to be unlocked: under the 15
         * seconds the PC waits for an app window's first picture.
         */
        private const val LOCKED_START_WAIT_MS = 10_000L
        /** How often a clicked notification looks whether its app is back. */
        private const val AWAY_LOOK_MS = 250L
        /** How long before repeating an identical locked-paste warning for the same display. */
        private const val LOCKED_PASTE_WARN_MS = 10_000L
        /** Packets from the helper, at most. */
        private const val MAX_PACKET = 8 shl 20

        @Volatile private var instance: AppWindows? = null
        @Volatile private var lastListedSecondary: Pair<Long, Set<Pair<String, Int>>>? = null
        /** The last list's sharper-icon sources, by package and user id (0: main user); null before any list. */
        @Volatile private var sources: Map<Pair<String, UInt>, ListedSource>? = null
        private val sourcesLock = Any()

        /** Whether [display] is one an app runs on for a PC. */
        fun isWindowDisplay(display: Int): Boolean =
            display > 0 && instance?.windows?.values?.any { it.display == display } == true

        /** Closes the app windows of [pc]. */
        fun closeFor(pc: String) {
            instance?.let { it.windows.values.filter { window -> window.pc == pc }.forEach(it::close) }
        }

        /** Ends the desktop that waits for [pc], or for any PC when null: this phone's user tapped Stop. */
        fun closeKept(pc: String? = null) {
            instance?.let { it.windows.values.filter { window -> window.kept && (pc == null || window.pc == pc) }.forEach(it::close) }
        }

        /** The link to [pc] dropped: its windows that wait for Elevated aren't opened again. The others end with their streams. */
        fun linkLost(pc: String) {
            val windows = instance ?: return
            for (window in windows.windows.values.filter { it.pc == pc && it.away }) {
                windows.lost(window)
                windows.close(window)
            }
        }

        /** Whether any PC has an app window open. */
        fun anyOpen(): Boolean = instance?.windows?.isNotEmpty() == true

        fun closeAllCurrent() {
            instance?.closeAll()
        }

        /**
         * The apps a PC may open in windows: launchable ones across owned
         * profiles, by name, with small icons. With [withOff], also the main
         * user's launchable apps that are turned off, marked `off`, for a PC
         * that may turn them on again (#762).
         */
        fun list(context: Context, withOff: Boolean = false): List<PhoneApp> {
            val manager = context.packageManager
            val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            val found = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                manager.queryIntentActivities(launcher, PackageManager.ResolveInfoFlags.of(0))
            } else {
                @Suppress("DEPRECATION")
                manager.queryIntentActivities(launcher, 0)
            }
            val used = HashSet<String>()
            val seen = HashSet<Pair<String, Int>>()
            val apps = ArrayList<Listed>()
            val mainByPkg = HashMap<String, Pair<String, IconSource>>()
            // Android's own icon for an app that has none, or one that can't be drawn.
            val generic: Pair<String, () -> Drawable?> = "default" to { manager.defaultActivityIcon }
            fun add(entry: Listed) {
                entry.icon = iconWithin(entry.source, IconBudget.ONE_BYTES, used)
                apps += entry
            }

            for (ri in found) {
                val info = ri.activityInfo
                val pkg = info.packageName
                if (pkg == context.packageName || !seen.add(pkg to 0)) continue
                val label = info.loadLabel(manager).toString().trim().ifEmpty { pkg }
                val source = IconSource(listOf(activityIcon(info, manager), appIcon(manager, pkg, info.applicationInfo), generic))
                mainByPkg[pkg] = label to source
                add(Listed(pkg, label, source))
            }
            if (withOff) {
                // Components of a turned-off app count as off too: only whole apps
                // turned off are added, not an app's own hidden entries.
                val withDisabled = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    manager.queryIntentActivities(
                        launcher,
                        PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_DISABLED_COMPONENTS.toLong()),
                    )
                } else {
                    @Suppress("DEPRECATION")
                    manager.queryIntentActivities(launcher, PackageManager.MATCH_DISABLED_COMPONENTS)
                }
                for (ri in withDisabled) {
                    val info = ri.activityInfo
                    val pkg = info.packageName
                    if (info.applicationInfo?.enabled != false) continue
                    if (pkg == context.packageName || !seen.add(pkg to 0)) continue
                    val label = info.loadLabel(manager).toString().trim().ifEmpty { pkg }
                    val source = IconSource(listOf(activityIcon(info, manager), generic))
                    add(Listed(pkg, label, source, off = true))
                }
            }

            var helperGen = 0L
            if (Elevated.supportsAppProfiles) {
                helperGen = Elevated.helperGeneration
                val myUser = android.os.Process.myUserHandle()
                val myUserId = userIdOf(myUser)
                val secondaryEntries = Elevated.listSecondaryUserApps(myUserId)
                val allowedKinds = HashMap<Int, String>()
                val allowedKeys = HashSet<Pair<Int, String>>()
                for (entry in secondaryEntries) {
                    allowedKinds.putIfAbsent(entry.userId, entry.profileKind)
                    allowedKeys += entry.userId to entry.pkg
                }

                // Owned unlocked Work / Clone profiles exposed via LauncherApps.
                val coveredUsers = HashSet<Int>()
                val unavailableUsers = HashSet<Int>()
                val workProfiles = HashMap<Int, android.os.UserHandle>()
                val launcherApps = context.getSystemService(android.content.pm.LauncherApps::class.java)
                val userManager = context.getSystemService(android.os.UserManager::class.java)
                for (profile in runCatching { launcherApps?.profiles }.getOrNull().orEmpty()) {
                    if (profile == myUser) continue
                    val userId = userIdOf(profile)
                    val profileKind = allowedKinds[userId] ?: continue
                    if (HelperApps.isExcludedProfileId(userId)) continue
                    val unavailable = runCatching {
                        userManager != null &&
                            (userManager.isQuietModeEnabled(profile) || !userManager.isUserUnlocked(profile))
                    }.getOrDefault(false)
                    val excludedType = Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM &&
                        runCatching {
                            val userType = launcherApps?.getLauncherUserInfo(profile)?.userType.orEmpty()
                            HelperApps.isExcludedProfileType(userType)
                        }.getOrDefault(false)
                    if (unavailable || excludedType) {
                        unavailableUsers += userId
                        continue
                    }
                    if (profileKind == "work") workProfiles[userId] = profile else coveredUsers += userId
                    val activities = runCatching { launcherApps?.getActivityList(null, profile) }.getOrNull().orEmpty()
                    for (info in activities) {
                        val pkg = info.applicationInfo?.packageName ?: continue
                        if (pkg == context.packageName || (userId to pkg) !in allowedKeys || !seen.add(pkg to userId)) continue
                        val label = info.label?.toString()?.trim().orEmpty().ifEmpty {
                            mainByPkg[pkg]?.first ?: pkg
                        }
                        val cacheKey = "${pkg}@${userId}|${profileKind}|${info.applicationInfo?.sourceDir}|${info.applicationInfo?.icon}"
                        // Work profile icons carry Android's native briefcase badge; clone icons stay unbadged so the PC adds its badge once.
                        val own: Pair<String, () -> Drawable?> =
                            cacheKey to { if (profileKind == "work") info.getBadgedIcon(0) else info.getIcon(0) }
                        val source = IconSource(listOf(own) + (mainByPkg[pkg]?.second?.candidates ?: listOf(generic)))
                        add(Listed(pkg, label, source, userId = userId.toUInt(), profileKind = profileKind))
                    }
                }

                // LauncherApps can omit work entries as well as entire OEM clone profiles.
                // Use the helper's list for those entries, unless Android reported the profile unavailable.
                for (entry in secondaryEntries) {
                    val userId = entry.userId
                    if (userId !in 1..MAX_APP_USER || userId in coveredUsers || userId in unavailableUsers ||
                        HelperApps.isExcludedProfileId(userId)
                    ) continue
                    val pkg = entry.pkg
                    if (pkg == context.packageName || !seen.add(pkg to userId)) continue
                    val base = mainByPkg[pkg]
                    val label = entry.label.ifEmpty { base?.first ?: loadFallbackLabel(manager, pkg) }
                    val fallback = base?.second?.candidates ?: listOf(appIcon(manager, pkg, installed(manager, pkg)), generic)
                    val profile = workProfiles[userId]
                    val source = IconSource(if (profile == null) fallback else fallback.map { (key, load) ->
                        "${key}@${userId}|work" to { load()?.let { manager.getUserBadgedIcon(it, profile) } }
                    })
                    add(Listed(pkg, label, source, userId = userId.toUInt(), profileKind = entry.profileKind))
                }
            }

            // An app's clones carry its name: told apart by the one given on the phone, or a number (#1513).
            val clones = apps.filter { it.userId != null && it.profileKind == "clone" }
                .associateBy { CloneNames.Clone(it.pkg, it.userId!!.toInt(), it.label) }
            val numbers = CloneNames.numbers(clones.keys.toList()) { pkg ->
                found.filter { it.activityInfo.packageName == pkg }
                    .mapTo(HashSet()) { it.activityInfo.loadLabel(manager).toString().trim() }
            }
            for ((clone, entry) in clones) {
                val number = numbers[clone] ?: continue
                entry.label = context.getString(R.string.app_clone_label, entry.label.take(MAX_CLONED_LABEL), number)
            }

            // All the icons in one answer have a budget: past it, the core
            // drops the icons of the apps listed last (#1223). Over it, the
            // biggest are drawn smaller until all fit.
            val cap = IconBudget.cap(apps.map { it.icon?.size ?: 0 })
            if (cap < IconBudget.ONE_BYTES) {
                for (entry in apps) {
                    if ((entry.icon?.size ?: 0) > cap) entry.icon = iconWithin(entry.source, cap, used)
                }
            }

            // Before unused drawings are forgotten below.
            val newSources = HashMap<Pair<String, UInt>, ListedSource>()
            for (entry in apps) {
                val source = revSource(entry.source, entry.off, used) ?: continue
                entry.rev = source.rev
                newSources[entry.pkg to (entry.userId ?: 0u)] = source
            }
            synchronized(sourcesLock) {
                // Keep turned-off apps' sources, for a PC that listed them earlier.
                if (!withOff) {
                    val listed = apps.mapTo(HashSet()) { it.pkg to (it.userId ?: 0u) }
                    sources?.forEach { (key, source) ->
                        if (source.off && key !in listed) newSources[key] = source
                    }
                }
                sources = newSources
            }

            val listedSecondary = apps
                .mapNotNull { a -> a.userId?.let { a.pkg to it.toInt() } }
                .toSet()
            lastListedSecondary = if (Elevated.supportsAppProfiles && helperGen > 0L && helperGen == Elevated.helperGeneration) {
                helperGen to listedSecondary
            } else {
                null
            }
            apps.sortWith(compareBy<Listed>({ it.label.lowercase() }, { it.userId ?: 0u }))
            // Forget uninstalled and updated apps' icons.
            icons.keys.retainAll(used)
            return apps.map {
                PhoneApp(
                    pkg = it.pkg,
                    label = it.label,
                    icon = it.icon,
                    iconRev = it.rev,
                    userId = it.userId,
                    profileKind = it.profileKind,
                    off = it.off,
                )
            }
        }

        /**
         * Sharper icons of [keys]: one entry each, in order, blank if unlisted, undrawable or not
         * the icon the last list showed.
         */
        fun icons(context: Context, keys: List<AppIconKey>): List<PhoneAppIcon> {
            // A PC holding a list from before this process started asks without listing again.
            if (sources == null) {
                synchronized(sourcesLock) {
                    if (sources == null) list(context, withOff = true)
                }
            }
            val listed = sources.orEmpty()
            return keys.map { key ->
                val source = listed[key.pkg to (key.userId ?: 0u)]
                // Not cached with the list's drawings: the PC keeps these itself.
                val png = source?.let(::sharpened)?.takeIf { it.size <= HD_ICON_BYTES }
                PhoneAppIcon(
                    pkg = key.pkg,
                    userId = key.userId,
                    rev = if (png == null) null else source.rev,
                    png = png,
                )
            }
        }

        /** An app on its way into the list, with where its icon comes from. */
        private class Listed(
            val pkg: String,
            var label: String,
            val source: IconSource,
            val userId: UInt? = null,
            val profileKind: String? = null,
            val off: Boolean = false,
        ) {
            var icon: ByteArray? = null
            var rev: String? = null
        }

        /** Where a listed icon came from: [key] is the one its drawings are kept under. */
        private class ListedSource(val key: String, val load: () -> Drawable?, val rev: String, val off: Boolean)

        /**
         * Where an app's icon can come from, best first, each with the key
         * its drawings are kept under: the next is tried when one can't be
         * drawn, or not small enough.
         */
        private class IconSource(val candidates: List<Pair<String, () -> Drawable?>>)

        internal fun userIdOf(handle: android.os.UserHandle): Int {
            val parcel = android.os.Parcel.obtain()
            return try {
                handle.writeToParcel(parcel, 0)
                parcel.setDataPosition(0)
                parcel.readInt()
            } finally {
                parcel.recycle()
            }
        }

        private fun loadFallbackLabel(manager: PackageManager, pkg: String): String = runCatching {
            installed(manager, pkg)?.let { manager.getApplicationLabel(it).toString().trim() }.orEmpty().ifEmpty { pkg }
        }.getOrDefault(pkg)

        /** The launcher entry's own icon. */
        private fun activityIcon(
            info: android.content.pm.ActivityInfo,
            manager: PackageManager,
        ): Pair<String, () -> Drawable?> =
            "${info.packageName}|${info.applicationInfo?.sourceDir}|${info.iconResource}" to { info.loadIcon(manager) }

        /** The app's icon, for an entry whose own can't be drawn or one known only by its package. */
        private fun appIcon(
            manager: PackageManager,
            pkg: String,
            appInfo: android.content.pm.ApplicationInfo?,
        ): Pair<String, () -> Drawable?> =
            "${pkg}|app|${appInfo?.sourceDir}|${appInfo?.icon}" to { appInfo?.let { manager.getApplicationIcon(it) } }

        private fun installed(manager: PackageManager, pkg: String): android.content.pm.ApplicationInfo? = runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                manager.getApplicationInfo(pkg, PackageManager.ApplicationInfoFlags.of(0))
            } else {
                @Suppress("DEPRECATION")
                manager.getApplicationInfo(pkg, 0)
            }
        }.getOrNull()

        /**
         * Icons drawn for earlier lists, at each of [IconBudget.SIZES] asked
         * for so far (empty when it couldn't be drawn), by package, its
         * installed APK (a new path after every update) and icon: drawing and
         * compressing every icon again made every list slow to arrive.
         */
        private val icons = ConcurrentHashMap<String, Array<ByteArray?>>()
        private val NO_ICON = ByteArray(0)

        private const val MAX_APP_USER = 100_000

        /** The protocol's `HD_ICON_PX` and `MAX_HD_ICON_BYTES`. */
        private const val HD_ICON_PX = 96
        private const val HD_ICON_BYTES = 48 * 1024

        /** A PC keeps 100 characters of a name: room for a clone's number after it. */
        private const val MAX_CLONED_LABEL = 70

        /** The first of [source]'s icons that draws within [maxBytes], at the biggest size that does. */
        private fun iconWithin(source: IconSource, maxBytes: Int, used: MutableSet<String>): ByteArray? {
            for ((key, load) in source.candidates) {
                drawn(key, maxBytes, used, load)?.let { return it }
            }
            return null
        }

        /**
         * The first of [source]'s icons that draws, with its revision. Drawn
         * outside the list's budget so the revision doesn't depend on the app count.
         */
        private fun revSource(source: IconSource, off: Boolean, used: MutableSet<String>): ListedSource? {
            for ((key, load) in source.candidates) {
                drawn(key, Int.MAX_VALUE, used, load)?.let { return ListedSource(key, load, iconRevHex(it), off) }
            }
            return null
        }

        /** [source]'s icon at [HD_ICON_PX]. If it's another one by now, the next list draws it anew. */
        private fun sharpened(source: ListedSource): ByteArray? {
            val drawable = runCatching { source.load() }.getOrNull()
            val png = drawable?.let { sharpIcon(source.rev, HD_ICON_PX) { size -> drawPng(it, size) } }
            if (png == null) icons.remove(source.key)
            return png
        }

        private fun drawn(key: String, maxBytes: Int, used: MutableSet<String>, load: () -> Drawable?): ByteArray? {
            used += key
            val pngs = icons.getOrPut(key) { arrayOfNulls(IconBudget.SIZES.size) }
            var drawable: Drawable? = null
            var loaded = false
            for ((i, size) in IconBudget.SIZES.withIndex()) {
                val png = pngs[i] ?: run {
                    if (!loaded) {
                        drawable = runCatching { load() }.getOrNull()
                        loaded = true
                    }
                    val made = drawable?.let { runCatching { drawPng(it, size) }.getOrNull() } ?: NO_ICON
                    pngs[i] = made
                    made
                }
                if (png.isNotEmpty() && png.size <= maxBytes) return png
            }
            return null
        }

        /** A PNG of [drawable] at [size] pixels square; `null` when nothing shows (all transparent). */
        private fun drawPng(drawable: Drawable, size: Int): ByteArray? {
            val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
            try {
                drawable.setBounds(0, 0, size, size)
                drawable.draw(Canvas(bitmap))
                val pixels = IntArray(size * size)
                bitmap.getPixels(pixels, 0, size, 0, 0, size, size)
                if (pixels.none { it ushr 24 != 0 }) return null
                return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
            } finally {
                bitmap.recycle()
            }
        }
    }
}

/** An icon's revision: the first 8 bytes of the SHA-256 of [bytes], as 16 lowercase hex digits. */
internal fun iconRevHex(bytes: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(bytes).take(8)
        .joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }

/**
 * What [draw] gives at [sharpSize], or `null` when the icon it draws isn't the one of revision [rev].
 * Once an app is updated, Android can't read the icon of the version that was listed and draws its
 * own instead. Under the same revision, a PC would keep that one for good.
 */
internal fun sharpIcon(rev: String, sharpSize: Int, draw: (Int) -> ByteArray?): ByteArray? {
    fun drawn(size: Int) = runCatching { draw(size) }.getOrNull()
    // As the list draws it: the biggest size that shows anything.
    val listed = IconBudget.SIZES.asSequence().mapNotNull(::drawn).firstOrNull() ?: return null
    return if (iconRevHex(listed) == rev) drawn(sharpSize) else null
}

/** How long a closing window waits to tell the PC why; a healthy link answers in milliseconds. */
internal const val ENDED_WAIT_MS = 1_500L

/**
 * Runs [say] on this thread for at most [timeoutMs], and never throws: a
 * request on a stalled link waits up to 10 s for its answer.
 */
internal fun sayBriefly(timeoutMs: Long = ENDED_WAIT_MS, say: suspend () -> Unit) {
    runCatching { runBlocking { withTimeoutOrNull(timeoutMs) { say() } } }
}
