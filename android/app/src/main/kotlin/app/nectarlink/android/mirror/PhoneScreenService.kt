// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.Log
import android.widget.Toast
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.service.ForegroundServiceStart
import app.nectarlink.core.PhoneScreenStop
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** Whoever has the phone now may not be who said yes: [remind] a minute after [start], then every ten. */
internal class Reminders(private val main: Handler, private val remind: () -> Unit) {
    private val next = object : Runnable {
        override fun run() {
            remind()
            main.postDelayed(this, EVERY_MS)
        }
    }

    fun start() {
        main.postDelayed(next, FIRST_MS)
    }

    fun stop() = main.removeCallbacks(next)

    companion object {
        const val FIRST_MS = 60_000L
        const val EVERY_MS = 10 * 60_000L
    }
}

/**
 * Shows this phone's screen on another phone or tablet, after [PhoneScreenAskActivity]'s yes:
 * always from Android's own screen capture, also with Elevated, so Android's sign and its rules
 * for protected apps count. It ends when the phone is locked: Android does that by itself only
 * in newer versions, so this listens for the screen going off, and the core checks the lock.
 * Nothing here keeps the screen on, so the phone locks as it always does.
 */
class PhoneScreenService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val main = Handler(Looper.getMainLooper())
    private var projection: MediaProjection? = null
    private var encoder: ScreenEncoder? = null
    private var sign: ShownSign? = null
    @Volatile private var shown: PhoneScreenShare.Question? = null

    private val core get() = (application as NectarlinkApplication).core

    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = end(PhoneScreenStop.LOCKED)
    }

    private val reminders = Reminders(main) { shown?.let { PhoneScreenShare.remind(this, it) } }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val ask = intent?.getLongExtra(EXTRA_ASK, -1) ?: -1
        val question = PhoneScreenShare.question(ask)
        val consent = intent?.let { IntentCompat.getParcelableExtra(it, EXTRA_CONSENT, Intent::class.java) }
        if (question == null || consent == null || projection != null) {
            // Over before it began. A start Android insists on needs a moment in the foreground.
            if (projection == null) {
                if (intent?.getBooleanExtra(ForegroundServiceStart.EXTRA_FOREGROUND_START, false) == true) {
                    MirrorService.createChannel(this)
                    val note = androidx.core.app.NotificationCompat.Builder(this, MirrorService.CHANNEL)
                        .setSmallIcon(app.nectarlink.android.R.drawable.ic_notification).build()
                    val type = MirrorService.fallbackForegroundType(Build.VERSION.SDK_INT)
                    runCatching { ServiceCompat.startForeground(this, PhoneScreenShare.SHOWN_ID, note, type) }
                }
                stopEverything()
            }
            return START_NOT_STICKY
        }
        PhoneScreenShare.createChannels(this)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION else 0
        val granted = runCatching {
            // Who sees it says so before anything is captured.
            ServiceCompat.startForeground(this, PhoneScreenShare.SHOWN_ID, PhoneScreenShare.shownNotification(this, question), type)
            getSystemService(MediaProjectionManager::class.java).getMediaProjection(intent.getIntExtra(EXTRA_RESULT, 0), consent)
        }.onFailure { Log.w(TAG, "can't show the screen", it) }.getOrNull()
        if (granted == null) {
            PhoneScreenShare.end(this, ask, PhoneScreenStop.FAILED)
            stopEverything()
            return START_NOT_STICKY
        }
        projection = granted
        current = this
        shown = question
        val away = IntentFilter(Intent.ACTION_SCREEN_OFF).apply {
            // Another of the phone's users takes over.
            addAction(Intent.ACTION_USER_BACKGROUND)
        }
        ContextCompat.registerReceiver(this, screenOff, away, ContextCompat.RECEIVER_NOT_EXPORTED)
        granted.registerCallback(object : MediaProjection.Callback() {
            // Stopped in Android's own sign, or by locking.
            override fun onStop() {
                end(if (PhoneScreenShare.locked(this@PhoneScreenService)) PhoneScreenStop.LOCKED else PhoneScreenStop.STOPPED)
            }
        }, main)
        PhoneScreenShare.started(this, question)
        sign = ShownSign(this, question.name) { end(PhoneScreenStop.STOPPED) }.also { it.show() }
        // The panel stays as it is, whatever a PC's app windows want, and it may go off.
        StreamPower.set(this, POWER, streaming = true, needsPanelOn = true, mayLock = true)
        reminders.start()
        scope.launch { stream(question, granted) }
        return START_NOT_STICKY
    }

    private suspend fun stream(question: PhoneScreenShare.Question, granted: MediaProjection) {
        val stream = runCatching { core.phoneScreenOpen(question.ask) }.getOrElse {
            // The core ended it, or the other device is gone: both say so themselves.
            Log.w(TAG, "can't open the stream", it)
            end(PhoneScreenStop.FAILED)
            return
        }
        PhoneScreenShare.sending(this, question.ask)
        val codec = core.mirrorCodecs(question.peerId).firstOrNull() ?: "h264"
        main.post {
            if (projection !== granted) {
                stream.end()
                return@post
            }
            encoder = ScreenEncoder(this, granted, stream, question.maxSize, question.fps, question.bitrate, codec) {
                // By itself: whoever ended it before this came first.
                end(PhoneScreenStop.FAILED)
            }.also { it.start() }
        }
    }

    /** Ends the view: the core tells the other device, and the capture stops whether or not the core still runs. */
    private fun end(why: PhoneScreenStop) {
        val ended = shown ?: return
        PhoneScreenShare.end(this, ended.ask, why)
        PhoneScreenShare.over(this, ended.ask)
    }

    private fun stopEverything() {
        val ended = shown
        shown = null
        if (current === this) current = null
        encoder?.stop()
        encoder = null
        projection?.let {
            runCatching { unregisterReceiver(screenOff) }
            runCatching { it.stop() }
        }
        projection = null
        sign?.hide()
        sign = null
        reminders.stop()
        StreamPower.set(this, POWER, streaming = false)
        if (ended != null) PcInput.viewerGone()
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        // Android took the service down: nobody would say who sees the screen any more.
        end(PhoneScreenStop.STOPPED)
        stopEverything()
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "PhoneScreen"
        private const val EXTRA_ASK = "ask"
        private const val EXTRA_RESULT = "result"
        private const val EXTRA_CONSENT = "consent"
        private const val POWER = "phone_screen"

        @Volatile private var current: PhoneScreenService? = null

        /** Shows the screen for [question], with the consent Android just gave. */
        internal fun start(context: Context, question: PhoneScreenShare.Question, result: Int, consent: Intent) {
            // A PC's question was answered while this one waited: one device sees the screen at a time.
            MirrorService.sharesScreenWith()?.let { pc ->
                Toast.makeText(context.applicationContext, MirrorService.alreadyShared(context, pc), Toast.LENGTH_LONG).show()
                return PhoneScreenShare.end(context, question.ask, PhoneScreenStop.FAILED)
            }
            val intent = Intent(context, PhoneScreenService::class.java)
                .putExtra(EXTRA_ASK, question.ask)
                .putExtra(EXTRA_RESULT, result)
                .putExtra(EXTRA_CONSENT, consent)
            ForegroundServiceStart.start(context, intent).onFailure {
                Log.w(TAG, "can't start showing the screen", it)
                PhoneScreenShare.end(context, question.ask, PhoneScreenStop.FAILED)
            }
        }

        /** The view [ask] is over. */
        internal fun stop(ask: Long) {
            val service = current ?: return
            service.main.post { if (service.shown?.ask == ask) service.stopEverything() }
        }

        /** Ends the view, whoever sees it: a banking app opens, or NectarLink stops. */
        fun stopCurrent() {
            val service = current ?: return
            service.main.post { service.end(PhoneScreenStop.STOPPED) }
        }

        /** The other device lost its place in the picture. */
        fun keyframe(peerId: String) {
            val service = current?.takeIf { it.shown?.peerId == peerId } ?: return
            service.main.post { service.encoder?.requestKeyframe() }
        }
    }
}
