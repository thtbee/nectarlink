// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioManager
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.telecom.TelecomManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.elevated.CallAudio
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.ElevatedCallAudioStream
import app.nectarlink.android.service.ForegroundServiceStart
import app.nectarlink.core.MirrorSendResult
import app.nectarlink.core.VideoPacketKind
import app.nectarlink.core.mirrorAudioConfig
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

// UniFFI copies the frame into an owned Rust Vec before send returns.
internal fun callFrame(chunk: ByteArray, read: Int): ByteArray =
    if (read == chunk.size) chunk else chunk.copyOf(read)

/**
 * The call in progress's sound on a PC (`call.audio`, docs/protocol/calls.md §2.6):
 * the Elevated helper's [CallAudio] connection carries the other party to the
 * PC and the PC's microphone into the call. Runs in the foreground with an
 * ongoing notification saying where the sound went, whose Back to phone
 * button gives it back. Ends with the call, when the PC stops, on that tap, and
 * when the link to the PC is lost: at once when the core says it's offline,
 * and after [CallAudioStall.STALL_MS] without the PC's microphone, so a link
 * that went quiet doesn't leave the call silent until QUIC gives up (about 15 s).
 * When the phone stops letting the helper reach the sound while the call goes
 * on, the PC is told so (`call.audio.stop` with reason `lost`) rather than
 * seeing it flip back.
 *
 * An app's voice chat (`call.audio.app`, §2.7) is carried the same way; it
 * ends when the app leaves the chat instead of when Telecom says so.
 */
class CallAudioService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val pcId = intent?.getStringExtra(EXTRA_PC)
        when (intent?.action) {
            ACTION_START -> {
                // Started with startForegroundService: in the foreground before anything else.
                createChannel(this)
                val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
                } else {
                    0
                }
                val startedFg = runCatching {
                    ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(pcId.orEmpty()), type)
                }.onFailure {
                    Log.w(TAG, "can't enter call sound foreground service", it)
                }.isSuccess
                val socket = synchronized(lock) { active?.takeIf { it.pcId == pcId && !it.started } }
                if (!startedFg) {
                    if (socket != null) {
                        end(socket)
                        core().callAudioStop(socket.pcId)
                    } else if (synchronized(lock) { active } == null) {
                        stopSelf(startId)
                    }
                    return START_NOT_STICKY
                }
                when {
                    socket != null -> carry(socket.also { it.started = true })
                    // A sound moved again before its first start came: this one stays for it.
                    synchronized(lock) { active } == null -> stopSelf(startId)
                }
            }
            ACTION_BACK -> {
                if (intent.getBooleanExtra(ForegroundServiceStart.EXTRA_FOREGROUND_START, false) &&
                    synchronized(lock) { active } == null
                ) {
                    promoteForStop(pcId.orEmpty())
                }
                // The phone's user took the sound back: the PC hears it.
                val current = synchronized(lock) { active }
                end(current)
                if (current != null) core().callAudioStop(current.pcId)
            }
            else -> {
                if (intent?.getBooleanExtra(ForegroundServiceStart.EXTRA_FOREGROUND_START, false) == true &&
                    synchronized(lock) { active } == null
                ) {
                    promoteForStop(pcId.orEmpty())
                }
                if (synchronized(lock) { active } == null) stopSelf(startId)
            }
        }
        return START_NOT_STICKY
    }

    private fun promoteForStop(pcId: String) {
        createChannel(this)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
        } else {
            0
        }
        runCatching { ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(pcId), type) }
    }

    private fun carry(call: Active) {
        call.startedAt = SystemClock.elapsedRealtime()
        val watch = watch(call)
        scope.launch {
            try {
                val stream = core().callAudioOpen(call.pcId) ?: run {
                    core().callAudioStop(call.pcId)
                    return@launch
                }
                try {
                    if (stream.send(VideoPacketKind.CONFIG, 0u, mirrorAudioConfig(CallAudio.RATE.toUInt(), 1u)) ==
                        MirrorSendResult.CLOSED
                    ) {
                        return@launch
                    }
                    // The PC plays the call now; the phone's copy goes quiet (#133).
                    // An app's sound is taken off the phone altogether.
                    if (call.app == null) CallEarpiece.quiet(this@CallAudioService)
                    val input = call.socket.inputStream
                    val chunk = ByteArray(CallAudio.CHUNK_BYTES)
                    var samples = 0L
                    while (true) {
                        // A connection closed under it (the PC stopped, or Back to phone) ends here too.
                        val read = try {
                            input.read(chunk)
                        } catch (_: IOException) {
                            -1
                        }
                        if (read <= 0) break
                        val timeUs = samples * 1_000_000L / CallAudio.RATE
                        samples += read / 2
                        if (stream.send(VideoPacketKind.FRAME, timeUs.toULong(), callFrame(chunk, read)) ==
                            MirrorSendResult.CLOSED
                        ) {
                            break
                        }
                    }
                } finally {
                    stream.end()
                    stream.close()
                }
                // The helper stopped sending by itself: the call ended, or the phone
                // stopped letting it reach the sound while the call went on (#1183).
                if (synchronized(lock) { active === call }) ended(call)
            } catch (e: Exception) {
                Log.w(TAG, "call sound failed", e)
                core().callAudioStop(call.pcId)
            } finally {
                watch.cancel()
                end(call)
            }
        }
    }

    /**
     * The helper stopped sending [call]'s sound with nobody asking: tells the PC whether
     * the call ended or the phone lost the sound while the call goes on, which a PC
     * says out loud instead of flipping back with no word (#1183).
     */
    private suspend fun ended(call: Active) {
        // On a hang-up the helper can stop a moment before Telecom says the call is over.
        delay(END_SETTLE_MS)
        if (synchronized(lock) { active !== call }) return
        // Why the helper ended it, which way failed and how, when it said: the PC logs it too (#1429).
        val why = Elevated.takeCallAudioEnded()
        val going = call.app?.let { app ->
            app.callId?.let { core().appCalls.has(it) } ?: (app.playing() != false)
        } ?: CallAudio.inCall(telecomInCall(), audioMode())
        if (going) {
            Log.w(TAG, "the call's sound stopped reaching the PC while the call went on: ${why ?: "the helper didn't say why"}")
            core().callAudioLost(call.pcId, why)
            // The phone's user hears why too: the core keeps this call on the phone from now on (#1343).
            // An app's chat doesn't stay on the phone: it can be moved again.
            if (call.app == null) showLost(call.pcId)
        } else {
            core().callAudioStop(call.pcId)
        }
    }

    /**
     * Says on the phone that the call's sound came back because this phone stopped letting
     * NectarLink send it, and that the call stays here: the PC says so too, and a second
     * On PC for this call is refused rather than flipping back again (#1343).
     */
    @SuppressLint("MissingPermission")
    private fun showLost(pcId: String) {
        val pcName = core().state.value.nameOf(pcId).orEmpty().ifEmpty { getString(R.string.your_pc) }
        val text = getString(R.string.call_audio_lost_text, pcName)
        val notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.call_audio_lost_title))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setAutoCancel(true)
            .setTimeoutAfter(LOST_SHOWN_MS)
            .build()
        runCatching { NotificationManagerCompat.from(this).notify(LOST_NOTIFICATION_ID, notification) }
    }

    /** Whether Telecom has a call, or null without the phone permission to ask. */
    @SuppressLint("MissingPermission")
    private fun telecomInCall(): Boolean? {
        if (!PhoneCalls.canFollow(this)) return null
        return runCatching { getSystemService(TelecomManager::class.java)?.isInCall }.getOrNull()
    }

    private fun audioMode(): Int = getSystemService(AudioManager::class.java)?.mode ?: AudioManager.MODE_NORMAL

    /**
     * Gives the call back to the phone when the PC's microphone stops arriving: the PC records
     * it without pause for as long as it has the call, so a gap means the link is gone, and
     * the phone's own volume, kept low meanwhile, must not stay that way. Also ends it when
     * Telecom says the call is over: the helper no longer does while the call's sound still
     * comes (#1290). Without the permission to ask, the call ending stops the PC's
     * microphone, and that gap ends it.
     */
    private fun watch(call: Active) = scope.launch {
        val left = VoiceChatRules.LeftWatch(APP_LEFT_MS)
        var askedAt = 0L
        while (isActive) {
            delay(CallAudioStall.CHECK_MS)
            if (synchronized(lock) { active !== call }) return@launch
            // Telecom knows nothing of apps' chats: an app call ends with its
            // notification, and any app's chat when the app stops playing it.
            val app = call.app
            if (app != null && SystemClock.elapsedRealtime() - askedAt >= APP_ASK_MS) {
                askedAt = SystemClock.elapsedRealtime()
                if (left.left(app.playing(), askedAt) && app.callId?.let { core().appCalls.has(it) } != false) {
                    Log.w(TAG, "the app stopped playing its voice chat; the sound is back on the phone")
                    core().callAudioLost(call.pcId, "the app left its voice chat")
                    end(call)
                    return@launch
                }
            }
            val over = if (app == null) telecomInCall() == false else app.callId?.let { !core().appCalls.has(it) } == true
            if (over) {
                core().callAudioStop(call.pcId)
                end(call)
                return@launch
            }
            if (CallAudioStall.stalled(SystemClock.elapsedRealtime(), call.startedAt, call.heardAt)) {
                Log.w(TAG, "the PC's microphone stopped arriving; the call is back on the phone")
                core().callAudioStop(call.pcId)
                end(call)
                return@launch
            }
        }
    }

    /** Closes [call]'s connection (the helper gives the sound back) and, if it's the last, stops. */
    private fun end(call: Active?) {
        val last = synchronized(lock) {
            if (call != null && active === call) active = null
            active == null
        }
        call?.let { runCatching { it.socket.close() } }
        if (last) {
            CallEarpiece.end(this)
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
    }

    private fun core() = (application as NectarlinkApplication).core

    private fun notification(pcId: String): Notification {
        val pcName = core().state.value.nameOf(pcId).orEmpty().ifEmpty { getString(R.string.your_pc) }
        val back = PendingIntent.getService(
            this,
            1,
            Intent(this, CallAudioService::class.java).setAction(ACTION_BACK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.call_audio_notification_title, pcName))
            .setContentText(getString(R.string.call_audio_notification_text))
            .setOngoing(true)
            // Pops up once (the channel makes no sound), then stays while the sound is on the PC.
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .addAction(0, getString(R.string.call_audio_back), back)
            .build()
    }

    override fun onDestroy() {
        end(synchronized(lock) { active })
        scope.cancel()
        super.onDestroy()
    }

    /** A call's sound carried to [pcId] over the helper's [socket]. */
    private class Active(
        val pcId: String,
        val socket: ElevatedCallAudioStream,
        /** The app whose voice chat this is, null for a phone call. */
        val app: AppSound? = null,
    ) {
        @Volatile var started = false

        /** When [carry] began, and when the PC's microphone last arrived (0 before the first), on the elapsed clock. */
        @Volatile var startedAt = 0L

        @Volatile var heardAt = 0L
    }

    /** An app's voice chat: the app's [uid], and the app call's ID when it posts one. */
    internal class AppSound(val uid: Int, val callId: String?) {
        /** Whether the app plays voice chat now, or null if the helper can't say. */
        fun playing(): Boolean? = Elevated.voiceChatUids()?.contains(uid)
    }

    companion object {
        private const val TAG = "CallAudioService"

        /** How often the helper is asked whether the app still plays, and how long it may not. */
        private const val APP_ASK_MS = 2_000L
        private const val APP_LEFT_MS = 10_000L
        /** High importance without sound or vibration, so it pops up quietly. */
        private const val CHANNEL = "call_audio_on_pc"
        private const val NOTIFICATION_ID = 21
        private const val LOST_NOTIFICATION_ID = 22

        /** How long the word that the call's sound came back stays up. */
        private const val LOST_SHOWN_MS = 60_000L
        private const val ACTION_START = "app.nectarlink.android.calls.CALL_AUDIO_START"
        private const val ACTION_BACK = "app.nectarlink.android.calls.CALL_AUDIO_BACK"
        private const val EXTRA_PC = "pc"

        /** How long after the helper stops the call is checked, so a hang-up isn't taken for a lost sound. */
        private const val END_SETTLE_MS = 400L

        private val lock = Any()
        private var active: Active? = null

        /**
         * A PC asked for the call's sound: opens the helper's side first, so a
         * phone that can't reach it says no, then starts carrying it. Blocks
         * briefly (called off the main thread).
         */
        fun start(context: Context, pcId: String): Boolean =
            startWith(pcId, open = { Elevated.openCallAudio() }, launch = launcher(context, pcId))

        /**
         * A PC asked for an app's voice chat: the app [pkg], or the app call
         * [callId]. As [start]; false too when that app isn't in a voice chat,
         * or the helper can't tell.
         */
        fun startApp(context: Context, pcId: String, pkg: String?, callId: String?): Boolean {
            val application = context.applicationContext as NectarlinkApplication
            val playing = Elevated.voiceChatUids()
            val uid = if (callId != null) {
                application.core.appCalls.uidOf(callId)
            } else {
                playing?.firstOrNull { pkg in context.packageManager.getPackagesForUid(it).orEmpty() }
            } ?: return false
            // A call's notification alone isn't enough: the app must be in its voice chat.
            if (!VoiceChatRules.mayTake(uid, playing)) return false
            return startWith(
                pcId = pcId,
                open = { Elevated.openAppCallAudio(uid) },
                launch = launcher(context, pcId),
                app = AppSound(uid, callId),
            )
        }

        private fun launcher(context: Context, pcId: String): () -> Unit {
            val intent = Intent(context, CallAudioService::class.java).setAction(ACTION_START).putExtra(EXTRA_PC, pcId)
            return { ForegroundServiceStart.start(context, intent).getOrThrow() }
        }

        internal fun startWith(
            pcId: String,
            open: () -> ElevatedCallAudioStream?,
            launch: () -> Unit,
            onFailure: (Throwable) -> Unit = { Log.w(TAG, "can't start the call sound service", it) },
            app: AppSound? = null,
        ): Boolean {
            val socket = open() ?: return false
            val next = Active(pcId, socket, app)
            val previous = synchronized(lock) { active.also { active = next } }
            previous?.let { runCatching { it.socket.close() } }
            return runCatching { launch() }
                .onFailure { err ->
                    onFailure(err)
                    synchronized(lock) {
                        if (active === next) active = null
                    }
                    runCatching { socket.close() }
                }
                .isSuccess
        }

        /** Whether a call's sound is on a PC now. */
        internal fun isCarrying(): Boolean = synchronized(lock) { active != null }

        internal fun hasActive(pcId: String): Boolean = synchronized(lock) { active?.pcId == pcId }

        /** [pcId] stopped taking the call's sound: the phone has it again. */
        fun stop(pcId: String) {
            val call = synchronized(lock) { active?.takeIf { it.pcId == pcId }?.also { active = null } }
            call?.let { runCatching { it.socket.close() } }
        }

        /**
         * The PC's microphone, for the call. Telecom's mute silences only the phone's own
         * microphone, not what's played into the call, so a muted call drops it here.
         */
        fun uplink(pcId: String, pcm: ByteArray) {
            val call = synchronized(lock) { active?.takeIf { it.pcId == pcId } } ?: return
            call.heardAt = SystemClock.elapsedRealtime()
            if (call.app == null && CallCompanion.controls()?.muted == true) return
            runCatching {
                val out = call.socket.outputStream
                synchronized(call) { out.write(pcm) }
            }
        }

        /** The link to [pcId] is gone: its call has nowhere to be heard but the phone. */
        fun linkLost(pcId: String) = stop(pcId)

        private fun createChannel(context: Context) {
            context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
                NotificationChannel(CHANNEL, context.getString(R.string.channel_call_audio), NotificationManager.IMPORTANCE_HIGH)
                    .apply {
                        setShowBadge(false)
                        setSound(null, null)
                        enableVibration(false)
                    },
            )
        }
    }
}

/** When a call's sound on a PC has stopped arriving from it. */
object CallAudioStall {
    /** How often the service looks. */
    const val CHECK_MS = 500L

    /** The longest the PC's microphone may be silent, once it has been heard. */
    const val STALL_MS = 3_000L

    /** The longest a PC may take to start its microphone after the phone began carrying the call. */
    const val START_MS = 10_000L

    /** All times on the same clock; [heardAt] is 0 until the PC's first packet. */
    fun stalled(now: Long, startedAt: Long, heardAt: Long): Boolean =
        if (heardAt == 0L) now - startedAt > START_MS else now - heardAt > STALL_MS
}
