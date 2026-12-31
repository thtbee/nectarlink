// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.AppOpsManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import android.util.Log
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.notifications.questionUri
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.ui.systemDialog

/** A PC asking for the screen (and its sound), or only the sound, with what it wants. */
data class MirrorRequest(
    val pcId: String,
    val maxSize: Int,
    val fps: Int,
    val bitrate: Int,
    val audio: Boolean,
    val stayAwake: Boolean = false,
    val screenOff: Boolean = false,
    /** Only the sound: the PC plays it without a window. */
    val soundOnly: Boolean = false,
    /**
     * With [soundOnly]: the PC goes without the sound rather than this phone
     * asking its user for it (its app windows, #1061). Without: the PC came back by itself
     * after a lost connection ([LostViews]). Never shown, so not in the intent.
     */
    val noPrompt: Boolean = false,
    /** Which one it is, by its PC's number ([endedBy]). It allows nothing. */
    val run: ULong? = null,
) {
    fun toIntent(intent: Intent): Intent = intent
        .putExtra("pc", pcId)
        .putExtra("maxSize", maxSize)
        .putExtra("fps", fps)
        .putExtra("bitrate", bitrate)
        .putExtra("audio", audio)
        .putExtra("stayAwake", stayAwake)
        .putExtra("screenOff", screenOff)
        .putExtra("soundOnly", soundOnly)
        .also { if (run != null) it.putExtra(EXTRA_RUN, run.toLong()) }

    companion object {
        /** [run] in an intent. */
        internal const val EXTRA_RUN = "run"

        internal fun runOf(intent: Intent): ULong? =
            if (intent.hasExtra(EXTRA_RUN)) intent.getLongExtra(EXTRA_RUN, 0).toULong() else null

        fun of(intent: Intent): MirrorRequest? = intent.getStringExtra("pc")?.let {
            MirrorRequest(
                it,
                intent.getIntExtra("maxSize", 1920),
                intent.getIntExtra("fps", 60),
                intent.getIntExtra("bitrate", 8_000_000),
                intent.getBooleanExtra("audio", false),
                intent.getBooleanExtra("stayAwake", false),
                intent.getBooleanExtra("screenOff", false),
                intent.getBooleanExtra("soundOnly", false),
                run = runOf(intent),
            )
        }
    }
}

/**
 * Asking the user: Android shows its screen capture prompt only from a
 * screen the user is on, so a PC's request waits in a notification; tapping
 * it opens [MirrorConsentActivity], which shows the prompt.
 */
object MirrorRequests {
    private const val CHANNEL = "mirror_requests"
    private const val TAG = "mirror"
    private const val EXTRA_ASKED_AT = "askedAt"

    /**
     * When a PC that still waits for its screen is told that nobody answered: later than a PC
     * from this version gives up by itself (`ANSWER_TIMEOUT` there), with words of its own.
     */
    internal const val PC_WAITS_MS = 135_000L

    /** How long the yeses of a question that came up take no tap: it may have been meant for what was there. */
    internal const val YES_AFTER_MS = 500L

    private val main by lazy { Handler(Looper.getMainLooper()) }

    /** What each PC waits for a tap for, and since when (elapsed realtime). */
    private val waiting = java.util.concurrent.ConcurrentHashMap<String, Pair<MirrorRequest, Long>>()

    /** Whether [pcId] waits for the screen. */
    internal fun waitsForScreen(pcId: String): Boolean = waiting[pcId]?.first?.soundOnly == false

    /** The last number each PC asked with, for the screen and for the sound alone. */
    private val newest = java.util.concurrent.ConcurrentHashMap<Pair<String, Boolean>, ULong>()

    private fun note(request: MirrorRequest) {
        request.run?.let { newest[request.pcId to request.soundOnly] = it }
    }

    /**
     * [request] with the number its PC waits for now. A PC that asks again while the question is up,
     * or while Android asks, waits for the newer one: a yes is for the same thing.
     */
    internal fun numbered(request: MirrorRequest): MirrorRequest {
        if (request.run == null) return request
        return request.copy(run = newest[request.pcId to request.soundOnly] ?: request.run)
    }

    /**
     * What each PC's last question was about. [waiting] forgets that with the answer, while Android's
     * own question may still be up.
     */
    private val lastQuestion = java.util.concurrent.ConcurrentHashMap<String, MirrorRequest>()

    /** When each PC last asked, whether or not it had to (elapsed realtime). */
    private val lastAsked = java.util.concurrent.ConcurrentHashMap<String, Long>()

    /**
     * Whether a stop from [pcId] is for the phone's sound, which it ends as it asks for the screen:
     * from a PC on 0.1.6 it can come after that request (#893).
     */
    internal fun isLateStop(pcId: String): Boolean {
        val asked = lastAsked[pcId] ?: return false
        return MirrorService.soundOnlyFor(pcId) && SystemClock.elapsedRealtime() - asked < MirrorService.LATE_STOP_MS
    }

    private fun question(pcId: String) = "screen $pcId"

    /** Whether a question's notification would show: not with NectarLink's, or these, turned off. */
    internal fun canNotify(context: Context): Boolean =
        NotificationManagerCompat.from(context).areNotificationsEnabled() &&
            // Not made yet: it will be, as [createChannel] makes it.
            context.getSystemService(NotificationManager::class.java)?.getNotificationChannel(CHANNEL)?.importance !=
            NotificationManager.IMPORTANCE_NONE

    fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_mirror_requests), NotificationManager.IMPORTANCE_HIGH),
        )
    }

    /**
     * Shows the request; false if it couldn't be shown: notifications are off for the
     * app and it isn't in front, where the consent screen opens by itself.
     *
     * With Elevated, asking off for the PC, and Android's prompt waived for NectarLink
     * (`PROJECT_MEDIA`), the helper opens the consent screen instead, so the request needs
     * no tap where the helper couldn't capture the screen itself (#1435).
     */
    fun show(context: Context, request: MirrorRequest, pcName: String): Boolean {
        note(request)
        if (!request.soundOnly) lastAsked[request.pcId] = SystemClock.elapsedRealtime()
        val name = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val byHelper = openByHelper(
            available = app.nectarlink.android.service.PcAutoStart.available,
            inForeground = inForeground(context),
            askOn = MirrorAsk.mustAsk(context, request.pcId),
            noPrompt = request.noPrompt,
            promptWaived = promptWaived(context),
        )
        if (byHelper && app.nectarlink.android.service.PcAutoStart.tryMirror(context, request, name)) return true
        return ask(context, request, name)
    }

    /**
     * Posts the request's notification and, with NectarLink in front and [open], opens
     * its consent screen too. False if neither could be done. Right after a no the PC gets
     * that one again, and nobody is asked ([AskPause]).
     */
    internal fun ask(context: Context, request: MirrorRequest, pcName: String, open: Boolean = true): Boolean {
        val pcId = request.pcId
        if (AskPause.holds(pcId)) {
            // For the sound alone too: "couldn't ask" would send people to look for what's wrong.
            main.postDelayed({ if (waiting[pcId] == null) MirrorConsentActivity.onRefused(context, pcId) }, AppWindowRequests.CANT_ASK_MS)
            return true
        }
        val notifications = ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED && canNotify(context)
        val name = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val activityIntent = consentIntent(context, request, name)
        val tapped = tapped(activityIntent)
        val pending = PendingIntent.getActivity(
            context,
            request.pcId.hashCode(),
            tapped,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val asks = MirrorAsk.mustAsk(context, request.pcId)
        val asked = request to SystemClock.elapsedRealtime()
        waiting[pcId] = asked
        lastQuestion[pcId] = request
        val text = text(context, request.soundOnly, asks)
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(
                context.getString(
                    when {
                        request.soundOnly -> R.string.mirror_request_title_sound
                        request.audio -> R.string.mirror_request_title_both
                        else -> R.string.mirror_request_title
                    },
                    name,
                ),
            )
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(pending)
            .setTimeoutAfter(OpenQuestions.STAYS_MS)
            // Not a call: a request the user answers (calls are the only CATEGORY_CALL).
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .apply {
                if (!asks) return@apply
                val no = PendingIntent.getBroadcast(
                    context,
                    request.pcId.hashCode(),
                    request.toIntent(Intent(context, NotNowReceiver::class.java)).setData(uriOf(request)),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
                addAnswers(context, tapped, request.pcId.hashCode(), no)
            }
            .setGroup(ownGroup(TAG, request.pcId))
            .build()
        val posted = notifications && runCatching {
            createChannel(context)
            NotificationManagerCompat.from(context).notify(TAG, request.pcId.hashCode(), notification)
        }.isSuccess
        // Opened without a tap: asks first if the user wants this PC to ask (see MirrorConsentActivity).
        // Soon after a no only where nothing else can show it, and never over Android's own question
        // for this PC, which would end that.
        val opened = open && inForeground(context) && !(posted && AskPause.quiet(pcId)) &&
            (
                OpenQuestions.any(question(pcId)) { (it as? MirrorConsentActivity)?.androidAsks == true } ||
                    runCatching { context.startActivity(Intent(activityIntent).putExtra(OPENED_UNASKED, true)) }.isSuccess
                )
        if (!posted && !opened) {
            waiting.remove(pcId, asked)
            return false
        }
        // An older PC waits until it's told. The sound's gives up by itself.
        if (!request.soundOnly) {
            main.postDelayed({ if (waiting.remove(pcId, asked)) MirrorConsentActivity.onRefused(context, pcId) }, PC_WAITS_MS)
        }
        return true
    }

    /**
     * Whether Android's own capture can take over a mirroring that goes on ([CableReturn]) without
     * asking anyone: its prompt is waived, and NectarLink is in front, where the consent screen opens.
     */
    internal fun sharesUnasked(context: Context): Boolean = promptWaived(context) && inForeground(context)

    /** Lets Android's own capture take over [request], where [sharesUnasked]. False if it can't. */
    internal fun shareUnasked(context: Context, request: MirrorRequest, pcName: String): Boolean = runCatching {
        context.startActivity(consentIntent(context, request, pcName).putExtra(OPENED_UNASKED, true))
    }.isSuccess

    /** What a yes to a request covers, or what else to know before the tap. Without Elevated, Android asks too, each time. */
    internal fun text(context: Context, soundOnly: Boolean, asks: Boolean): String {
        val text = context.getString(requestText(soundOnly, asks))
        if (!asks || soundOnly || Elevated.running || promptWaived(context)) return text
        return text + " " + context.getString(R.string.mirror_request_android_too)
    }

    /** Which of a PC's questions this is: the sound's and the screen's are two. */
    private fun uriOf(request: MirrorRequest) = questionUri(if (request.soundOnly) "sound" else "screen", request.pcId)

    /** [question], opened by a tap: on its own, whatever is open already ([OpenQuestions] closes that). */
    internal fun tapped(question: Intent): Intent = Intent(question).addFlags(Intent.FLAG_ACTIVITY_MULTIPLE_TASK)

    /**
     * Allow, Always allow this PC and Not now, for a question that [open] shows in full. The
     * yeses open it too, so a locked phone wants its unlock first, on every Android.
     */
    internal fun NotificationCompat.Builder.addAnswers(context: Context, open: Intent, id: Int, no: PendingIntent) {
        // Answered on this phone, not on a watch.
        setLocalOnly(true)
        for ((answer, label) in listOf(ALLOW to R.string.action_allow, ALWAYS to R.string.action_always_allow_pc)) {
            // The action keeps the two apart: Android doesn't look at extras for that.
            val yes = PendingIntent.getActivity(
                context,
                id,
                Intent(open).setAction(answer),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            addAction(NotificationCompat.Action.Builder(0, context.getString(label), yes).setAuthenticationRequired(true).build())
        }
        addAction(0, context.getString(R.string.action_not_now), no)
    }

    /**
     * The same question on the screen. A tap that a PC made there doesn't count
     * ([PcInput.answeredByPc]): the question closes, and the request waits on.
     */
    internal fun askDialog(activity: Activity, title: String, text: String, always: () -> Unit, allow: () -> Unit, no: () -> Unit): AlertDialog {
        fun own(answer: () -> Unit) = if (PcInput.answeredByPc(activity)) activity.finishOverlay() else answer()
        val dialog = activity.systemDialog()
            .setTitle(title)
            .setMessage(text)
            .setPositiveButton(R.string.action_allow) { _, _ -> own(allow) }
            .setNeutralButton(R.string.action_always_allow_pc) { _, _ -> own(always) }
            .setNegativeButton(R.string.action_not_now) { _, _ -> no() }
            .setOnCancelListener { no() }
            .show()
        // A touch beside it was likely meant for what was there before: only Back and Not now are a no.
        dialog.setCanceledOnTouchOutside(false)
        // Nothing may lie over a yes and pass a tap meant for something else through to it.
        for (button in listOf(AlertDialog.BUTTON_POSITIVE, AlertDialog.BUTTON_NEUTRAL)) {
            dialog.getButton(button)?.apply {
                filterTouchesWhenObscured = true
                isEnabled = false
                postDelayed({ isEnabled = true }, YES_AFTER_MS)
            }
        }
        return dialog
    }

    /** Not now, from the notification. */
    class NotNowReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val request = MirrorRequest.of(intent) ?: return
            refuse(context, request)
        }
    }

    /**
     * This phone's user said no to [request], and with it to all this PC waits for; or with
     * [byUser] false the phone can't share it.
     */
    internal fun refuse(context: Context, request: MirrorRequest, from: Activity? = null, byUser: Boolean = true) {
        if (byUser) AskPause.no(request.pcId)
        val waited = dismiss(context, request.pcId, except = from)
        AppWindowRequests.turnDown(context, request.pcId, null)
        ScreenYes.takeBack(request.pcId)
        if (!request.soundOnly || waited?.soundOnly == false) MirrorConsentActivity.onRefused(context, request.pcId)
    }

    /** Starts [request], which a yes to its PC's app window covers. */
    internal fun start(context: Context, request: MirrorRequest, pcName: String) {
        if (request.soundOnly || !Elevated.running || !MirrorService.startElevated(context, request)) show(context, request, pcName)
    }

    /**
     * The line under a request's title: what a yes covers for a PC that has to ask ([askOn]).
     * For any other only Android still wants the tap, so it says that (#1420).
     */
    @StringRes
    internal fun requestText(soundOnly: Boolean, askOn: Boolean): Int = when {
        soundOnly && askOn -> R.string.mirror_ask_sound_text
        soundOnly -> R.string.mirror_request_text_sound
        askOn -> R.string.mirror_request_text
        else -> R.string.mirror_request_text_android
    }

    /** The consent screen for [request], from [pcName]. */
    internal fun consentIntent(context: Context, request: MirrorRequest, pcName: String): Intent =
        request.toIntent(Intent(context, MirrorConsentActivity::class.java))
            .setData(uriOf(request))
            .putExtra("pcName", pcName)
            .putExtra(EXTRA_ASKED_AT, SystemClock.elapsedRealtime())
            .addFlags(CONSENT_INTENT_FLAGS)

    internal fun inForeground(context: Context): Boolean {
        val am = context.getSystemService(android.app.ActivityManager::class.java)
        return am?.runningAppProcesses?.any {
            it.pid == android.os.Process.myPid() &&
                it.importance == android.app.ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
        } == true
    }

    /**
     * Whether Android shares the screen with NectarLink without its own prompt: the
     * `PROJECT_MEDIA` app-op Elevated allows (never in the Google Play build).
     */
    internal fun promptWaived(context: Context): Boolean {
        if (BuildConfig.PLAY) return false
        val ops = context.getSystemService(AppOpsManager::class.java) ?: return false
        return runCatching {
            val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                // Deprecated on 37 for attribution-aware checks; this one is only the app's own.
                @Suppress("DEPRECATION")
                ops.unsafeCheckOpNoThrow(OP_PROJECT_MEDIA, Process.myUid(), context.packageName)
            } else {
                @Suppress("DEPRECATION")
                ops.checkOpNoThrow(OP_PROJECT_MEDIA, Process.myUid(), context.packageName)
            }
            mode == AppOpsManager.MODE_ALLOWED
        }.getOrDefault(false)
    }

    private const val OP_PROJECT_MEDIA = "android:project_media"

    /**
     * Whether the Elevated helper opens a request's consent screen rather than it waiting
     * for a tap: in a build that may ([available], not Google Play's), with NectarLink not
     * in front (it opens there by itself), asking off for the PC, a request that may ask
     * at all, and Android's prompt waived, so nothing pops up on the phone uninvited.
     */
    internal fun openByHelper(
        available: Boolean,
        inForeground: Boolean,
        askOn: Boolean,
        noPrompt: Boolean,
        promptWaived: Boolean,
    ): Boolean = available && !inForeground && !askOn && !noPrompt && promptWaived

    /** What the consent screen does first. */
    internal enum class Step {
        /** Says the sound goes too, with Continue or Cancel, or with the answers of [Ask]. */
        ExplainSound,

        /** Allow, Always allow this PC or Not now, for a PC that has to ask. */
        Ask,

        /** Straight to Android's prompt (waived with Elevated). */
        Share,
    }

    /**
     * The consent screen's first step. With asking off ([askOn] false) outside the Play
     * build ([play] false), it goes on at once when opened by the helper ([byHelper]), when
     * sound can already be captured ([canCaptureSound]), or when the screen opened by itself
     * ([openedUnasked]) with Android's prompt waived ([promptWaived], #1435, #1478).
     * Otherwise the sound is explained first, and a request that opened by itself
     * asks first only for a PC that has to ask ([askOn], #1420): with asking off it
     * shares. A tap on the request asks too where Android's prompt, which would, is waived,
     * or not needed with Elevated running ([elevated]).
     * One that's [answered] already isn't asked again: only a missing sound permission, or
     * the Play build, still explains the sound.
     */
    internal fun firstStep(
        audio: Boolean,
        openedUnasked: Boolean,
        byHelper: Boolean,
        askOn: Boolean,
        promptWaived: Boolean = false,
        canCaptureSound: Boolean = true,
        play: Boolean = false,
        answered: Boolean = false,
        elevated: Boolean = false,
    ): Step = when {
        answered && (!audio || (canCaptureSound && !play)) -> Step.Share
        !play && !askOn && (byHelper || canCaptureSound || (promptWaived && openedUnasked)) -> Step.Share
        audio -> Step.ExplainSound
        (openedUnasked || byHelper || promptWaived || elevated) && askOn && !answered -> Step.Ask
        else -> Step.Share
    }

    /** Takes the request of [pcId] away wherever it shows ([except] there), and says what it was if it still waits. */
    fun dismiss(context: Context, pcId: String, except: Activity? = null): MirrorRequest? {
        NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())
        OpenQuestions.close(question(pcId), except)
        val (request, askedAt) = waiting.remove(pcId) ?: return null
        return request.takeIf { SystemClock.elapsedRealtime() - askedAt < OpenQuestions.STAYS_MS }
    }

    /** The PC stopped its request with number [run], or an earlier one: that one goes, and a newer one stays. */
    internal fun stopped(context: Context, pcId: String, run: ULong) {
        if (endedBy(lastQuestion[pcId]?.let(::numbered)?.run, run)) dismiss(context, pcId)
    }

    /** [activity] has the request of [pcId] on the screen; false when its PC doesn't wait any more, or had its no. */
    internal fun opened(activity: MirrorConsentActivity, pcId: String): Boolean {
        val askedAt = activity.intent.getLongExtra(EXTRA_ASKED_AT, SystemClock.elapsedRealtime())
        return !AskPause.answered(pcId, askedAt) && OpenQuestions.opened(question(pcId), activity, askedAt)
    }

    internal fun gone(activity: MirrorConsentActivity, pcId: String) = OpenQuestions.gone(question(pcId), activity)

    /** Set when the request opened by itself because NectarLink was on screen, not from a tap. */
    internal const val OPENED_UNASKED = "openedUnasked"

    /** Set when the Elevated helper opened the request, with asking off for its PC ([show]). */
    internal const val OPENED_BY_HELPER = "openedByHelper"

    /** The answers of a question's notification, as its intents' actions. */
    internal const val ALLOW = "app.nectarlink.android.mirror.ALLOW"
    internal const val ALWAYS = "app.nectarlink.android.mirror.ALWAYS"

    /**
     * A "document" for Android: each question ([questionUri]) has a task of its own, and one
     * that's open already comes to the front. Without that Android looks only at the kind of
     * screen, and shows the first PC's question again when a second PC asks.
     */
    internal const val CONSENT_INTENT_FLAGS =
        Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS or Intent.FLAG_ACTIVITY_NEW_DOCUMENT
}

/**
 * Shows Android's screen capture prompt for a PC's request, then starts
 * sharing. A PC that wants the sound too first gets the permission asked
 * for (once; without it, the screen is shared alone).
 */
class MirrorConsentActivity : ComponentActivity() {
    private var request: MirrorRequest? = null
    @Volatile private var prompting = false

    /** Whether Android's own question is up for this one. */
    internal val androidAsks: Boolean get() = prompting && !isFinishing
    /** An Allow for the screen was given here, and Android asks now. */
    private var agreed = false
    private var explanation: AlertDialog? = null

    private val sound = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        // Only the sound was asked for, and it can't be captured without this.
        if (!granted && request?.soundOnly == true) finishOverlay() else askForScreen()
    }

    /** The screen isn't shared: the PC stops waiting for it. For the sound alone it waits only so long. */
    private fun refuse(byUser: Boolean = true) {
        request?.let { MirrorRequests.refuse(this, it, from = this, byUser = byUser) }
        finishOverlay()
    }

    private val prompt = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val data = result.data
        val asked = request?.let(MirrorRequests::numbered)
        if (result.resultCode == Activity.RESULT_OK && data != null && asked != null) {
            // Android's own question may have taken longer than a yes lasts by itself.
            if (agreed) ScreenYes.give(asked.pcId)
            // A yes too, for a PC that NectarLink itself doesn't ask about.
            AskPause.lift(asked.pcId)
            MirrorService.start(this, asked, result.resultCode, data)
            finishOverlay()
        } else {
            refuse()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        request = MirrorRequest.of(intent)
        val asked = request ?: return finishOverlay()
        prompting = savedInstanceState?.getBoolean("prompting") == true
        agreed = savedInstanceState?.getBoolean("agreed") == true
        val byHelper = intent.getBooleanExtra(MirrorRequests.OPENED_BY_HELPER, false)
        val openedUnasked = intent.getBooleanExtra(MirrorRequests.OPENED_UNASKED, false)
        // Opened by a tap: it has to be this phone's owner's. The request stays for that one.
        if (!prompting && !byHelper && !openedUnasked && PcInput.answeredByPc(this)) return finishOverlay()
        if (!MirrorRequests.opened(this, asked.pcId)) return finishOverlay()
        if (prompting) return
        val answered = intent.action == MirrorRequests.ALLOW || intent.action == MirrorRequests.ALWAYS
        if (answered && agree(asked, always = intent.action == MirrorRequests.ALWAYS)) return
        val asks = !answered && MirrorAsk.mustAsk(this, asked.pcId)
        val promptWaived = MirrorRequests.promptWaived(this)
        val step = MirrorRequests.firstStep(
            audio = asked.audio,
            openedUnasked = openedUnasked,
            byHelper = byHelper,
            askOn = asks,
            promptWaived = promptWaived,
            canCaptureSound = SoundCapture.canCapture(this),
            play = BuildConfig.PLAY,
            answered = answered,
            elevated = Elevated.running,
        )
        val name = intent.getStringExtra("pcName") ?: getString(R.string.your_pc)
        when (step) {
            MirrorRequests.Step.ExplainSound -> if (asks) {
                ask(
                    asked,
                    getString(if (asked.soundOnly) R.string.mirror_request_title_sound else R.string.mirror_request_title_both, name),
                    getString(if (asked.soundOnly) R.string.mirror_request_explain_sound else R.string.mirror_request_text_both),
                )
            } else {
                explanation = systemDialog()
                    .setTitle(getString(if (asked.soundOnly) R.string.mirror_request_title_sound else R.string.mirror_request_title_both, name))
                    .setMessage(if (asked.soundOnly) R.string.mirror_request_explain_sound else R.string.mirror_request_text_both)
                    .setPositiveButton(R.string.disclosure_continue) { _, _ -> begin(asked) }
                    .setNegativeButton(R.string.action_cancel) { _, _ -> refuse() }
                    .setOnCancelListener { refuse() }
                    .show()
                    .apply { setCanceledOnTouchOutside(false) }
            }
            // With Elevated, Android may share the screen without its own prompt, so
            // a request that opened by itself asks here instead of starting at once.
            MirrorRequests.Step.Ask -> ask(asked, getString(R.string.mirror_request_title, name))
            MirrorRequests.Step.Share -> begin(asked, quiet = byHelper || (openedUnasked && promptWaived))
        }
    }

    /** The question, with what's [explained] first and what each yes covers under it. */
    private fun ask(asked: MirrorRequest, title: String, explained: String? = null) {
        val covers = MirrorRequests.text(this, asked.soundOnly, asks = true)
        explanation = MirrorRequests.askDialog(
            this,
            title,
            listOfNotNull(explained, covers).joinToString("\n\n"),
            always = { if (!agree(asked, always = true)) begin(asked) },
            allow = { if (!agree(asked, always = false)) begin(asked) },
            no = { refuse() },
        )
    }

    /**
     * This phone's user said yes to [asked]. A yes to the sound alone isn't one to the screen.
     * True when Elevated shares the screen now, as it does for a PC that needn't ask; it also
     * takes over from the phone's sound, which Android's own capture can't.
     */
    private fun agree(asked: MirrorRequest, always: Boolean): Boolean {
        MirrorRequests.dismiss(this, asked.pcId, except = this)
        AskPause.lift(asked.pcId)
        if (always) {
            MirrorAsk.set(this, asked.pcId, false)
        } else if (!asked.soundOnly) {
            ScreenYes.give(asked.pcId)
            agreed = true
        }
        // The app windows it asked for meanwhile go with it, or have to be asked for again.
        if (always || !asked.soundOnly) {
            AppWindowRequests.openWaiting(this, asked.pcId)
        } else {
            AppWindowRequests.turnDown(this, asked.pcId, AppWindowRequests.Unasked.NO_ANSWER)
        }
        if (asked.soundOnly || !Elevated.running || !MirrorService.startElevated(this, MirrorRequests.numbered(asked))) return false
        finishOverlay()
        return true
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putBoolean("prompting", prompting)
        outState.putBoolean("agreed", agreed)
        super.onSaveInstanceState(outState)
    }

    override fun onDestroy() {
        request?.let { MirrorRequests.gone(this, it.pcId) }
        explanation?.dismiss()
        super.onDestroy()
    }

    /**
     * Asks for the sound's permission if it's wanted and missing, then for the screen.
     * [quiet] (opened by the helper or unasked with a waived prompt) never asks for the
     * permission: the screen goes alone, and the sound alone doesn't start.
     */
    private fun begin(asked: MirrorRequest, quiet: Boolean = false) {
        prompting = true
        MirrorRequests.dismiss(this, asked.pcId, except = this)
        // Before Android asks for nothing.
        if (MirrorService.busyForAnother(this, asked)) return finishOverlay()
        val wantsSound = asked.audio && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            !SoundCapture.canCapture(this)
        when {
            !wantsSound -> askForScreen()
            !quiet -> sound.launch(Manifest.permission.RECORD_AUDIO)
            asked.soundOnly -> finishOverlay()
            else -> askForScreen()
        }
    }

    private fun askForScreen() {
        try {
            prompt.launch(getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent())
        } catch (e: ActivityNotFoundException) {
            // Some phones come without Android's prompt, or have it turned off (#1711).
            Log.w(TAG, "this phone has no screen capture prompt", e)
            Toast.makeText(applicationContext, R.string.mirror_no_prompt, Toast.LENGTH_LONG).show()
            refuse(byUser = false)
        }
    }

    internal companion object {
        private const val TAG = "MirrorConsent"

        /** Tells a PC that the screen it asked for isn't shared. Tests put their own here. */
        internal var onRefused: (Context, String) -> Unit = { context, pc ->
            (context.applicationContext as? NectarlinkApplication)?.core?.mirrorNotStarted(pc)
        }
    }
}
