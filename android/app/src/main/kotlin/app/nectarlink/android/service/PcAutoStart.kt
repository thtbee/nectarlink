// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.Activity
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.core.content.edit
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mic.MicService
import app.nectarlink.android.mirror.MirrorAsk
import app.nectarlink.android.mirror.MirrorRequest
import app.nectarlink.android.mirror.MirrorRequests
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.webcam.WebcamService
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Start without asking (#132): a PC the user chose turns on this phone's
 * camera or microphone as soon as it asks, with no tap on the phone.
 *
 * Android starts the camera and microphone only for an app on screen. The
 * Elevated helper may open an app's screen, so it opens [PcStartActivity],
 * which starts the request that just came in and closes. Without Elevated,
 * or if that fails, the request's notification is posted as always; while it
 * may still work, there's none, so it doesn't flash by (#1665).
 *
 * A PC's mirror request goes this way too ([tryMirror]) when Elevated couldn't
 * capture the screen itself and the PC isn't one the user wants asked.
 */
object PcAutoStart {
    enum class Kind { WEBCAM, MIC, MIRROR }

    internal data class Pending(
        val kind: Kind,
        val pcId: String,
        val at: Long,
        /** With [Kind.MIRROR]: what the PC asked for, and its name. */
        val mirror: MirrorRequest? = null,
        val pcName: String = "",
        /** Asks the user after all, if the PC still wants it. */
        val ask: () -> Unit = {},
    )

    private const val TAG = "PcAutoStart"
    private const val PREFS = "pc_auto_start"
    private const val KEY = "pcs"

    /** How long a request waits for [PcStartActivity] to open. */
    private const val PENDING_MS = 15_000L

    /**
     * How long a request waits for [PcStartActivity] before its notification is posted
     * after all: the phone didn't open it (a ROM that blocks it, or a screen that's off).
     */
    internal const val OPEN_MS = 4_000L

    /** The one shell command the helper runs for this (allowed by name in HelperAllowedCommands). */
    const val OPEN_COMMAND = "am start -n ${app.nectarlink.android.BuildConfig.APPLICATION_ID}/app.nectarlink.android.service.PcStartActivity"

    /** Oldest first. An app on the PC may want the camera and the microphone at once. */
    private val pending = mutableListOf<Pending>()
    @Volatile private var loaded = false
    private val _pcs = MutableStateFlow(emptySet<String>())

    /**
     * Whether this build has it: not the Play build, where a PC starting the
     * camera or microphone always waits for a tap on the phone.
     */
    val available: Boolean get() = !app.nectarlink.android.BuildConfig.PLAY

    /** The PCs that may start the camera and microphone without asking (none without [available]). */
    fun pcs(context: Context): StateFlow<Set<String>> {
        load(context)
        return _pcs.asStateFlow()
    }

    fun isOn(context: Context, pcId: String): Boolean = available && pcId in pcs(context).value

    @Synchronized
    fun set(context: Context, pcId: String, on: Boolean) {
        if (on && !available) return
        load(context)
        val next = if (on) _pcs.value + pcId else _pcs.value - pcId
        prefs(context).edit { putStringSet(KEY, next) }
        _pcs.value = next
    }

    @Synchronized
    private fun load(context: Context) {
        if (loaded) return
        _pcs.value = if (available) prefs(context).getStringSet(KEY, emptySet()).orEmpty().toSet() else emptySet()
        loaded = true
    }

    /**
     * Starts [kind] for [pcId] without asking, if the user chose that for it
     * and Elevated is running. Otherwise, or when that doesn't work, calls [ask],
     * which looks itself whether the PC still wants it.
     */
    fun startOrAsk(context: Context, kind: Kind, pcId: String, ask: () -> Unit) {
        if (!isOn(context, pcId) ||
            !Elevated.hasCapability(app.nectarlink.services.client.NectarlinkServiceContract.CAP_BACKGROUND_LAUNCH)
        ) {
            ask()
            return
        }
        openOrAsk(
            Pending(kind, pcId, SystemClock.elapsedRealtime(), ask = ask),
            open = { Elevated.runCommand(OPEN_COMMAND) },
            later = { delayMs, task -> Handler(Looper.getMainLooper()).postDelayed(task, delayMs) },
        )
    }

    /** [startOrAsk] once it may: [open] asks the helper for the screen. */
    internal fun openOrAsk(waiting: Pending, open: () -> Boolean, later: (Long, () -> Unit) -> Unit) {
        offer(waiting)
        if (!open()) {
            takeIf(waiting)
            waiting.ask()
            return
        }
        // It goes on waiting: a screen that was off may still come on, and start it then.
        later(OPEN_MS) { if (isWaiting(waiting)) waiting.ask() }
    }

    /**
     * Opens the consent screen for a PC's mirror request through the Elevated helper,
     * which Android lets open a screen where NectarLink may not (#1435). The caller
     * checked that the request may start without asking ([MirrorRequests.show]). False
     * when the helper can't: the caller asks as usual. If the screen doesn't open in
     * [OPEN_MS], the request's notification is posted then.
     */
    fun tryMirror(context: Context, request: MirrorRequest, pcName: String): Boolean {
        if (!available ||
            !Elevated.hasCapability(app.nectarlink.services.client.NectarlinkServiceContract.CAP_BACKGROUND_LAUNCH)
        ) {
            return false
        }
        val waiting = Pending(Kind.MIRROR, request.pcId, SystemClock.elapsedRealtime(), request, pcName)
        offer(waiting)
        if (!Elevated.runCommand(OPEN_COMMAND)) {
            takeIf(waiting)
            return false
        }
        val appContext = context.applicationContext
        Handler(Looper.getMainLooper()).postDelayed({
            if (takeIf(waiting)) MirrorRequests.ask(appContext, request, pcName)
        }, OPEN_MS)
        return true
    }

    /** Takes [request] if it's still the one waiting; whether it was. */
    @Synchronized
    internal fun takeIf(request: Pending): Boolean = pending.removeAll { it === request }

    @Synchronized
    private fun isWaiting(request: Pending): Boolean = pending.any { it === request }

    /** Puts [request] in place of the last one of its kind from that PC (for the screen, from any). */
    @Synchronized
    internal fun offer(request: Pending) {
        pending.removeAll { it.kind == request.kind && (it.kind == Kind.MIRROR || it.pcId == request.pcId) }
        pending += request
    }

    /** The next request that just came in, once; null when there's none or it's gone stale. */
    @Synchronized
    internal fun take(now: Long = SystemClock.elapsedRealtime()): Pending? {
        pending.removeAll { now - it.at !in 0..PENDING_MS }
        return pending.removeFirstOrNull()
    }

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    internal fun logStartFailed(error: Throwable) = Log.w(TAG, "can't start without asking", error)
}

/**
 * Opened by the Elevated helper for [PcAutoStart]: starts the camera or
 * microphone a chosen PC just asked for, now that the app is on screen, and
 * closes. Exported (the helper opens it as the shell), so it acts only on a
 * request from the last few seconds that the user allowed for that PC; opened
 * any other way it closes and does nothing.
 */
class PcStartActivity : Activity() {
    private var started = false

    override fun onCreate(savedInstanceState: android.os.Bundle?) {
        super.onCreate(savedInstanceState)
        // A phone on a stand is often locked; the camera starts there too.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) setShowWhenLocked(true)
    }

    override fun onResume() {
        super.onResume()
        // On screen now, as Android requires for the camera and microphone.
        if (!started) {
            started = true
            while (true) {
                val request = PcAutoStart.take() ?: break
                val done = runCatching { start(request) }.onFailure(PcAutoStart::logStartFailed).getOrDefault(false)
                if (!done) request.ask()
            }
        }
        finishOverlay()
    }

    /** False when the user has to be asked after all. */
    private fun start(request: PcAutoStart.Pending): Boolean {
        if (request.kind == PcAutoStart.Kind.MIRROR) {
            startMirror(request)
            return true
        }
        if (!PcAutoStart.isOn(this, request.pcId)) return false
        val core = (application as NectarlinkApplication).core
        val state = core.state.value
        when (request.kind) {
            PcAutoStart.Kind.WEBCAM -> {
                val webcam = state.webcamRequest?.takeIf { it.pcId == request.pcId } ?: return false
                if (!WebcamService.hasPermission(this)) return false
                if (!WebcamService.start(this, webcam.pcId, webcam.height, webcam.fps, webcam.camera)) return false
                core.clearWebcamRequest(webcam.pcId)
            }
            PcAutoStart.Kind.MIC -> {
                if (state.micRequestFrom != request.pcId || !MicService.hasPermission(this)) return false
                core.clearMicRequest(request.pcId)
                MicService.start(this, request.pcId)
            }
            // Started above: asking off for the PC lets it, not this choice.
            PcAutoStart.Kind.MIRROR -> {}
        }
        return true
    }

    /**
     * A PC's mirror request with asking off for it (#1435): its consent screen, which
     * goes straight to Android's prompt, waived with Elevated. Locked, or with asking
     * turned on since, the request waits for a tap as usual.
     */
    private fun startMirror(request: PcAutoStart.Pending) {
        val mirror = request.mirror ?: return
        val locked = getSystemService(android.app.KeyguardManager::class.java)?.isKeyguardLocked == true
        if (locked || MirrorAsk.mustAsk(this, request.pcId)) {
            MirrorRequests.ask(applicationContext, mirror, request.pcName, open = false)
            return
        }
        runCatching {
            startActivity(
                MirrorRequests.consentIntent(this, mirror, request.pcName).putExtra(MirrorRequests.OPENED_BY_HELPER, true),
            )
        }.onFailure {
            PcAutoStart.logStartFailed(it)
            MirrorRequests.ask(applicationContext, mirror, request.pcName, open = false)
        }
    }
}
