// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.util.Log
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.PenSample
import app.nectarlink.core.TouchPhase
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * What [Core] asks of a PC streaming its screen to this phone: start and stop
 * (`mirror.start` / `mirror.stop`, session 0), keyframes, input and the pen.
 *
 * The start and stop requests run one after another on the node's current run,
 * so a resumed view can't overtake its stop and a slow reply doesn't hold up
 * remote input. That chain belongs to one run: a request goes only into a run
 * that's up, it's cancelled with that run, and [forgetRequests] (from stop(),
 * under the same lock as the run's own fields) keeps the next run's first
 * request from waiting on it.
 *
 * The feed itself (formats, packets, the last keyframe, capture failures and
 * the secure screen) stays Core's; this only clears or sets the parts a
 * request changes, through the flows and [clearVideo] it's given.
 */
internal class CoreMirror(
    private val host: CoreHost,
    /** Core's lock for the run's node, scope and queues. */
    private val lock: Any,
    /** Core's ordered remote-input queue (dropped while no node runs). */
    private val remoteOp: (suspend (NectarlinkNode) -> Unit) -> Unit,
    /** The PC whose capture failed (Core's feed). */
    private val captureFailed: MutableStateFlow<String?>,
    /** The PC whose secure desktop is up (Core's feed). */
    private val secureScreen: MutableStateFlow<Core.PcMirrorSecureScreenState?>,
    /** Drops the format and last keyframe Core keeps for a PC's stream. */
    private val clearVideo: (String) -> Unit,
    /** Core's: which queued input is too late to send. */
    private val backlog: InputBacklog = InputBacklog(),
    /** Tells the typing fields that a PC missed some of what was typed. */
    private val typingLost: (String) -> Unit = {},
    /** How long a PC's question may go without an answer ([Why.ASKING]). */
    private val answerMs: Long = ANSWER_MS,
    /** Core's: whether something of that PC shows here now. */
    private val isPictured: (String) -> Boolean = { false },
    /** Core's: whether that PC goes by the numbers of mirrorings, so a stop is for one of them. */
    private val numbers: (String) -> Boolean = { false },
    /** How long a view that goes while its PC asks may take to come back ([stopPcMirror]). */
    private val turnMs: Long = TURN_MS,
) {
    // Guarded by lock and cleared when the current core run stops.
    private var lastRequest: Job? = null

    @Volatile private var penFailureLogged = false

    /** Why a PC isn't asked for its screen or webcam again by itself. */
    enum class Why {
        /** It stopped showing it here. */
        STOPPED,

        /** Its user said no, or didn't answer. It doesn't ask again for a minute. */
        REFUSED,

        /** It asks its user now. A yes is the picture. */
        ASKING,

        /** It has no screen that this device could be a monitor with. */
        NO_MONITOR,
    }

    data class Held(val pcId: String, val why: Why)

    /** Ends [Why.ASKING] with a PC that doesn't say how it ended. */
    @Volatile private var answerTimer: Job? = null

    /** Takes the question on a PC back, once the view that waits for its answer stays away. */
    private val leaving = java.util.concurrent.ConcurrentHashMap<String, Job>()

    private val _held = MutableStateFlow<Held?>(null)

    /** That PC isn't asked again until somebody here wants it to be: only a lost connection comes back by itself. */
    val held: StateFlow<Held?> = _held.asStateFlow()

    /** The PC whose screen or webcam a view here asked for. */
    @Volatile private var viewing: String? = null

    private fun isHeld(id: String) = _held.value?.pcId == id

    private fun isAsking(id: String) = _held.value == Held(id, Why.ASKING)

    private fun letGo(id: String) {
        stopAsking(id)
        _held.update { it?.takeIf { held -> held.pcId != id } }
    }

    private fun stopAsking(id: String) {
        if (isAsking(id)) answerTimer?.cancel()
        _held.update { it?.takeIf { held -> held != Held(id, Why.ASKING) } }
    }

    // Order just the screen requests, so a resumed view cannot overtake its stop
    // and a slow mirror reply does not hold up remote input.
    private fun enqueue(op: suspend (NectarlinkNode) -> Unit): Job? =
        synchronized(lock) {
            val currentRun = host.runScope ?: return@synchronized null
            val previous = lastRequest
            currentRun.launch {
                previous?.join()
                host.awaitStart()
                ensureActive()
                val activeNode = host.node ?: return@launch
                try {
                    op(activeNode)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.w(TAG, "PC mirror request failed", e)
                }
            }.also { lastRequest = it }
        }

    /** The run stopped: its requests are gone, and the next run's first one waits on none. */
    fun forgetRequests() {
        synchronized(lock) {
            lastRequest = null
        }
        // Its timer went with the run.
        _held.update { it?.takeIf { held -> held.why != Why.ASKING } }
    }

    /**
     * Asks a paired PC to start streaming its desktop screen to this phone (`mirror.start`,
     * session 0), or with [watch], what that PC player plays, with its sound (Play on phone).
     * With [sound] (Sound on phone), the PC's sound comes with its screen. With [camera], the
     * PC's webcam instead of its screen (`mirror.camera`): view only, without sound.
     * With [monitor], a new screen of that size that this device is the monitor of
     * (`mirror.monitor.phone`): nothing else of these then, but the sound.
     * [byPerson]: somebody here wants it now. Anything else doesn't ask a PC that's [held].
     */
    fun startPcMirror(
        id: String,
        maxSize: Int,
        fps: Int,
        bitrate: Int,
        watch: String?,
        display: Int?,
        clearCachedVideo: Boolean,
        sound: Boolean,
        window: String?,
        camera: Boolean,
        byPerson: Boolean,
        monitor: MonitorSize? = null,
    ): Job? {
        val left = leaving.remove(id)?.takeIf { it.isActive }
        left?.cancel()
        if (byPerson) letGo(id)
        viewing = id.takeIf { watch == null }
        if (isHeld(id)) {
            if (!isAsking(id)) captureFailed.value = id
            return null
        }
        // Not that view back, but another one: a yes to the question before would take its place.
        if (left != null) tellStopped(id)
        return enqueue { node ->
            // Stopped there while this waited its turn.
            if (!byPerson && isHeld(id)) return@enqueue
            start(node, id, maxSize, fps, bitrate, watch, display, clearCachedVideo, sound, window, camera, monitor)
        }
    }

    private suspend fun start(
        node: NectarlinkNode,
        id: String,
        maxSize: Int,
        fps: Int,
        bitrate: Int,
        watch: String?,
        display: Int?,
        clearCachedVideo: Boolean,
        sound: Boolean,
        window: String?,
        camera: Boolean,
        monitor: MonitorSize?,
    ) {
        captureFailed.compareAndSet(id, null)
        if (secureScreen.value?.pcId == id) secureScreen.value = null
        if (clearCachedVideo) clearVideo(id)
        try {
            if (monitor != null) node.startPcMonitor(
                id,
                maxSize.coerceIn(320, 2560).toUInt(),
                fps.coerceIn(10, 90).toUInt(),
                bitrate.coerceIn(500_000, 20_000_000).toUInt(),
                sound,
                monitor.width.toUInt(),
                monitor.height.toUInt(),
            ) else node.startPcMirror(
                id,
                maxSize.coerceIn(320, if (watch == null) 2560 else 1920).toUInt(),
                fps.coerceIn(10, if (watch == null) 90 else 60).toUInt(),
                bitrate.coerceIn(500_000, 20_000_000).toUInt(),
                watch,
                display?.takeIf { window == null && !camera }?.toUInt(),
                sound && window == null && !camera,
                window.takeIf { !camera },
                camera,
            )
        } catch (e: NectarlinkException) {
            val stopped = saysStopped(e)
            val asking = e is NectarlinkException.Denied && watch == null
            if (stopped && watch == null) _held.value = Held(id, Why.STOPPED)
            if (asking) awaitAnswer(id)
            if (!startMayStillCome(e, camera = camera, watching = watch != null, window = window != null)) captureFailed.value = id
            if (!stopped && !asking) host.message(host.describe(e))
        }
    }

    /** [id] answered that this phone may not see it yet: it asks its user. */
    internal fun awaitAnswer(id: String) {
        // How that ended can get here before the answer itself.
        if (captureFailed.value == id) return
        _held.value = Held(id, Why.ASKING)
        answerTimer?.cancel()
        answerTimer = host.runScope?.launch {
            delay(answerMs)
            if (isAsking(id)) refusedThere(id)
        }
    }

    /** The user of [id] said no, nobody answered there, or it doesn't ask again yet. */
    fun refusedThere(id: String) {
        if (viewing != id) return
        _held.value = Held(id, Why.REFUSED)
        captureFailed.value = id
    }

    /** [id] has no new screen for this device: somebody has to do something there first. */
    fun noMonitorThere(id: String) {
        if (viewing != id) return
        _held.value = Held(id, Why.NO_MONITOR)
        captureFailed.value = id
    }

    /** [id] couldn't start or go on: no answer is waited for any more. */
    fun failedThere(id: String) {
        stopAsking(id)
        captureFailed.value = id
    }

    /** `mirror.stop` from [id]: its user stopped sharing, or another device has its screen now. */
    fun stoppedThere(id: String) {
        if (viewing != id) return
        _held.value = Held(id, Why.STOPPED)
        if (secureScreen.value?.pcId == id) secureScreen.value = null
        captureFailed.value = id
    }

    /** The screen of [id] comes: allowed there after a refusal, say. */
    fun shows(id: String) = letGo(id)

    /**
     * Stops an active PC-to-phone screen mirror session (`mirror.stop`, session 0). While the PC
     * asks its user, that takes the question away there. A view that only turns with the phone is
     * back at once and waits on for the answer, so this waits for it. Not with a PC from before the
     * numbers: it keeps its question anyway, and a stop that comes late would end what began since.
     */
    fun stopPcMirror(id: String) {
        val asks = isAsking(id) && !isPictured(id) && numbers(id)
        if (viewing == id) viewing = null
        captureFailed.compareAndSet(id, null)
        if (secureScreen.value?.pcId == id) secureScreen.value = null
        clearVideo(id)
        if (!asks) {
            tellStopped(id)
            return
        }
        val away = host.runScope?.launch {
            delay(turnMs)
            // Asked anew after this, it's another question.
            stopAsking(id)
            tellStopped(id)
        } ?: return
        leaving.put(id, away)?.cancel()
    }

    private fun tellStopped(id: String) {
        enqueue { node -> node.stopPcMirror(id) }
    }

    /** Requests an immediate IDR keyframe from a paired PC streaming its screen. */
    fun requestPcMirrorKeyframe(id: String) {
        remoteOp { runCatching { it.requestPcMirrorKeyframe(id) } }
    }

    /** Sends a normalized touch, scroll, key, or text event to a paired PC during reverse mirroring. */
    fun sendPcMirrorInput(id: String, input: MirrorInputEvent) = send(id, input) { it.sendPcMirrorInput(id, input) }

    /** The same for a phone or tablet whose screen shows here. */
    fun sendPhoneScreenInput(id: String, input: MirrorInputEvent) = send(id, input) { it.phoneScreenInput(id, input) }

    private fun send(id: String, input: MirrorInputEvent, op: suspend (NectarlinkNode) -> Unit) {
        val stamp = backlog.stamp()
        val typing = input is MirrorInputEvent.Key || input is MirrorInputEvent.Text
        // A finger's lift always goes, or the PC would keep its button down.
        val evenLate = input is MirrorInputEvent.Touch && input.action == TouchPhase.UP
        remoteOp { node ->
            if (!evenLate && backlog.isLate(stamp)) {
                InputDrops.note(id, InputDrops.SCREEN, "late")
                if (typing) typingLost(id)
            } else {
                runCatching { op(node) }
                    .onFailure {
                        InputDrops.failed(id, InputDrops.SCREEN, it)
                        if (typing) typingLost(id)
                    }
            }
        }
    }

    /**
     * Sends stylus [samples] to a PC that offers `mirror.pen`, at once on the
     * calling thread: it only hands a datagram to the connection, so it never
     * waits, and skipping the remote-op queue keeps the pen's latency low. A
     * failure (PC gone, pen refused) is logged once; the PC lifts the pen when
     * it stops hearing from it.
     */
    fun sendPcMirrorPen(id: String, samples: List<PenSample>) {
        if (samples.isEmpty()) return
        val node = host.node ?: return
        runCatching { node.sendPcMirrorPen(id, samples) }
            .onSuccess { penFailureLogged = false }
            .onFailure {
                if (!penFailureLogged) {
                    penFailureLogged = true
                    Log.w(TAG, "pen input not sent", it)
                }
            }
    }

    private companion object {
        const val TAG = "Nectarlink"

        /** A PC's question stays open for a minute; one from before 0.1.9 doesn't say when it's over. */
        const val ANSWER_MS = 65_000L

        /** A view that turns with the phone is gone for less. */
        const val TURN_MS = 3_000L
    }
}

/** What this device is as a monitor of a PC, in pixels. */
data class MonitorSize(val width: Int, val height: Int)

/** Whether [e] is a PC's answer that its user stopped sharing, or that another device has its screen (docs/protocol/mirror.md §9.2). */
internal fun saysStopped(e: NectarlinkException): Boolean =
    e is NectarlinkException.Internal && listOf("STOPPED:", "IN_USE:").any(e.reason::startsWith)

/**
 * Whether [e] isn't a failure yet: a PC that hasn't allowed its screen, a window or its webcam
 * asks its user now, and once allowed, the stream arrives without asking again. It doesn't ask
 * about a player ([watching]). A screen says itself that its PC is away.
 */
internal fun startMayStillCome(e: NectarlinkException, camera: Boolean, watching: Boolean, window: Boolean): Boolean =
    when (e) {
        is NectarlinkException.Denied -> !watching
        is NectarlinkException.Offline -> !camera && !window
        else -> false
    }
