// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import android.Manifest
import android.app.AlertDialog
import android.app.KeyguardManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.annotation.RequiresApi
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.lifecycleScope
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.ui.systemDialog
import app.nectarlink.core.LinuxUnlockAttempt
import app.nectarlink.core.UnlockRefusal
import java.security.Signature
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.Cipher
import kotlin.random.Random
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.future.asDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withTimeoutOrNull

internal suspend fun <T> awaitUnlockResult(
    result: CompletableFuture<T?>,
    waitCancelled: suspend () -> Unit,
): T? = coroutineScope {
    val answer = result.asDeferred()
    val cancelled = async(start = CoroutineStart.UNDISPATCHED) { waitCancelled() }
    try {
        select {
            cancelled.onAwait { null }
            answer.onAwait { it }
        }
    } finally {
        cancelled.cancel()
    }
}

/**
 * Asks the phone's owner to use a PC's unlock key (ADR 0009): a high-priority notification
 * that opens [UnlockPromptActivity], which shows Android's biometric prompt naming the PC
 * and its account. The core's thread waits for the authorized crypto operation.
 */
object UnlockPrompts {
    private const val CHANNEL = "unlock_requests"
    private const val TAG = "unlock_req"
    private const val REFUSED_TAG = "unlock_refused"

    @RequiresApi(Build.VERSION_CODES.R)
    internal class Pending(
        val pcName: String,
        val userName: String,
        val enroll: Boolean,
        val crypto: BiometricPrompt.CryptoObject,
        val confirmed: CompletableFuture<String?>?,
    ) {
        val result = CompletableFuture<BiometricPrompt.CryptoObject?>()
        val showing = AtomicBoolean(false)
        val cancellationSignal = CancellationSignal()
        @Volatile var close: (() -> Unit)? = null

        /** How it ended without a key, once [end] ended it. */
        @Volatile var ending: UnlockPromptRules.Ending? = null
            private set

        /** Ends the request without a key, noting [how]; false when it had already ended. */
        fun end(how: UnlockPromptRules.Ending): Boolean {
            synchronized(this) {
                if (result.isDone) return false
                ending = how
                return result.complete(null)
            }
        }
    }

    private val pending = ConcurrentHashMap<Int, Pending>()
    // A task can remain in Recents across process restarts.
    private val ids = AtomicInteger(Random.nextInt(Int.MAX_VALUE / 2))

    internal fun pending(id: Int): Pending? = pending[id]

    /**
     * Asks, and waits up to [timeoutMs]: the cipher, now authorized for one use. Throws
     * [UnlockRefusal.Declined] when the owner said no or didn't answer, and
     * [UnlockRefusal.Dismissed] when the prompt closed without their answer (#929).
     */
    @RequiresApi(Build.VERSION_CODES.R)
    fun ask(context: Context, pcName: String, userName: String, enroll: Boolean, cipher: Cipher, timeoutMs: Long): Cipher =
        ask(context, Pending(pcName, userName, enroll, BiometricPrompt.CryptoObject(cipher), null), timeoutMs).cipher
            ?: throw UnlockRefusal.Declined()

    @RequiresApi(Build.VERSION_CODES.R)
    fun askToSign(
        context: Context,
        pcName: String,
        userName: String,
        signature: Signature,
        timeoutMs: Long,
        attempt: LinuxUnlockAttempt?,
        confirmed: CompletableFuture<String?>? = null,
    ): Signature = ask(
        context,
        Pending(pcName, userName, confirmed != null, BiometricPrompt.CryptoObject(signature), confirmed),
        timeoutMs,
        attempt,
    ).signature ?: throw UnlockRefusal.Declined()

    @RequiresApi(Build.VERSION_CODES.R)
    private fun ask(
        context: Context,
        request: Pending,
        timeoutMs: Long,
        attempt: LinuxUnlockAttempt? = null,
    ): BiometricPrompt.CryptoObject {
        if (attempt?.isCancelled() == true) throw UnlockRefusal.Declined()
        val id = ids.incrementAndGet()
        pending[id] = request
        val authorized = try {
            show(context, id, request)
            if (attempt == null) {
                runCatching { request.result.get(timeoutMs, TimeUnit.MILLISECONDS) }.getOrNull()
            } else {
                // This runs on the core's thread, inside its call into the app. Waiting for
                // cancellation is a call back into the core: made from this thread, the
                // bridge finished it by detaching the thread from Java while the outer
                // call was still running here, and Android aborted the app (#629). So
                // the wait happens on a thread of the app's own.
                runBlocking(Dispatchers.IO) {
                    withTimeoutOrNull(timeoutMs) { awaitUnlockResult(request.result, attempt::waitCancelled) }
                }
            }
        } finally {
            pending.remove(id)
            // Still open: nobody answered in time, or the PC took it back.
            if (request.end(UnlockPromptRules.Ending.UNANSWERED)) {
                Handler(Looper.getMainLooper()).post {
                    request.cancellationSignal.cancel()
                    request.close?.invoke()
                }
            }
            runCatching { NotificationManagerCompat.from(context).cancel(TAG, id) }
        }
        return authorized ?: throw UnlockPromptRules.refusal(request.ending)
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun show(context: Context, id: Int, request: Pending) {
        // Give each request its own task so an open comparison can't intercept the next prompt.
        val open = Intent(context, UnlockPromptActivity::class.java)
            .setData(Uri.fromParts("nectarlink-unlock", id.toString(), null))
            .putExtra(UnlockPromptActivity.EXTRA_ID, id)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NEW_DOCUMENT or Intent.FLAG_ACTIVITY_NO_ANIMATION)
        if (request.confirmed == null) open.addFlags(Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS)
        // Another PC's prompt is up or on its way: this one waits in a notification rather
        // than take the screen from it.
        if (pending.any { (other, asked) -> other != id && !asked.result.isDone }) {
            notify(context, id, request, open, overAnother = true)
            return
        }
        // Straight to the prompt when Android lets this app open a screen now (the app is in
        // front, may display over other apps, or is the PC's companion app); the notification
        // otherwise. Android drops a blocked start silently, so when it may well have worked the
        // notification waits a moment and only comes if the prompt didn't show.
        runCatching { context.startActivity(open) }
        // The Play build can't draw over other apps; as the PC's companion app it may still
        // open the prompt straight away.
        val mayOpen = Settings.canDrawOverlays(context) ||
            (BuildConfig.PLAY && app.nectarlink.android.companion.PcCompanion.isAssociated(context))
        if (mayOpen) {
            Handler(Looper.getMainLooper()).postDelayed({
                if (pending[id] === request && !request.showing.get()) notify(context, id, request, open)
            }, 1_500L)
        } else {
            notify(context, id, request, open)
        }
    }

    /**
     * Says on the phone that its key storage refused the key for [pcName], so
     * unlocking can't be set up there. The PC only hears that the phone can't.
     */
    fun keyRefused(context: Context, pcName: String) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        createChannel(context)
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.unlock_key_refused_title, pcName))
            .setContentText(context.getString(R.string.unlock_key_refused_text))
            .setStyle(NotificationCompat.BigTextStyle().bigText(context.getString(R.string.unlock_key_refused_text)))
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_ERROR)
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(REFUSED_TAG, pcName.hashCode(), notification) }
    }

    private fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_unlock_requests), NotificationManager.IMPORTANCE_HIGH),
        )
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun notify(context: Context, id: Int, request: Pending, open: Intent, overAnother: Boolean = false) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        createChannel(context)
        val tap = PendingIntent.getActivity(context, id, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val showsAccount = UnlockPromptRules.showsAccount(keyguardLocked(context))
        val title = if (request.enroll) {
            context.getString(R.string.unlock_enroll_title, request.pcName)
        } else {
            context.getString(R.string.unlock_request_title, request.pcName)
        }
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .apply { if (showsAccount) setContentText(context.getString(R.string.unlock_request_text, request.userName)) }
            .setContentIntent(tap)
            // Not on Play, which allows full-screen intents only to calling and alarm apps.
            .apply { if (!BuildConfig.PLAY && !overAnother) setFullScreenIntent(tap, true) }
            .setAutoCancel(true)
            // Not a call: a request the user answers (calls are the only CATEGORY_CALL).
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setGroup(ownGroup(TAG, id.toString()))
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, id, notification) }
    }

    /** Whether the phone's lock screen is up; when that can't be told, as if it were. */
    internal fun keyguardLocked(context: Context): Boolean =
        context.getSystemService(KeyguardManager::class.java)?.isKeyguardLocked != false
}

/**
 * What [UnlockPromptActivity] decides about its prompt (#929), kept apart to test.
 *
 * When it retries the prompt behind the phone's own unlock: some lock screens
 * close a biometric prompt opened over them at once with
 * `BIOMETRIC_ERROR_CANCELED`; asking Android to dismiss the lock screen first
 * costs the user a phone unlock, but beats a prompt that never stays. And what
 * a prompt's end tells the PC, and whether the prompt names the account.
 */
internal object UnlockPromptRules {
    /** `BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT`: the sensor gave up waiting for a finger. */
    const val ERROR_TIMEOUT = 3

    /** `BiometricPrompt.BIOMETRIC_ERROR_CANCELED`: the system closed the prompt. */
    const val ERROR_CANCELED = 5

    /** `BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT`: too many wrong fingers for now. */
    const val ERROR_LOCKOUT = 7

    /** `BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT`: too many, until the phone's PIN is used. */
    const val ERROR_LOCKOUT_PERMANENT = 9

    /** `BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED`: the owner backed out of the prompt. */
    const val ERROR_USER_CANCELED = 10

    /**
     * `BIOMETRIC_ERROR_NEGATIVE_BUTTON`, not public in the platform's prompt, whose Cancel
     * button calls its own listener; taken as the no it is should a phone send it.
     */
    const val ERROR_NEGATIVE_BUTTON = 13

    /** How soon after the prompt opened a system cancel counts as the lock screen's doing. */
    const val QUICK_CANCEL_MS = 1_000L

    /** How long the prompt waits for its window's focus before it opens anyway. */
    const val FOCUS_WAIT_MS = 1_000L

    /**
     * Whether a prompt that ended with [errorCode], [sinceShownMs] after it
     * opened, should be retried once the phone is unlocked: only a quick
     * system cancel on a locked phone, once per request, and never when this
     * app or the PC cancelled it ([cancelledHere]).
     */
    fun retryAfterUnlock(
        errorCode: Int,
        sinceShownMs: Long,
        keyguardLocked: Boolean,
        cancelledHere: Boolean,
        retriedAlready: Boolean,
    ): Boolean = errorCode == ERROR_CANCELED &&
        sinceShownMs in 0..QUICK_CANCEL_MS &&
        keyguardLocked &&
        !cancelledHere &&
        !retriedAlready

    /**
     * How a prompt ended without the owner's fingerprint. Five refusals in 15 minutes
     * stop the PC asking for a while; only the owner's no, or no answer at all, may
     * count toward that, never a prompt the phone closed by itself (#929).
     */
    enum class Ending {
        /** The owner said no: Cancel, backing out of the prompt, or too many wrong fingers. */
        REFUSED,

        /** Nobody answered in time. */
        UNANSWERED,

        /**
         * Closed without the owner's answer: the system cancelled it, the screen went off or
         * away, or the sensor couldn't be used.
         */
        DISMISSED,
    }

    /** What a prompt that ended with BiometricPrompt's [errorCode] says about its owner. */
    fun ending(errorCode: Int): Ending = when (errorCode) {
        ERROR_USER_CANCELED, ERROR_NEGATIVE_BUTTON, ERROR_LOCKOUT, ERROR_LOCKOUT_PERMANENT -> Ending.REFUSED
        ERROR_TIMEOUT -> Ending.UNANSWERED
        else -> Ending.DISMISSED
    }

    /**
     * What the PC hears: a decline, which counts toward its lockout, or a closed prompt,
     * which doesn't. A request that ended without a noted [ending] wasn't answered in time.
     */
    fun refusal(ending: Ending?): UnlockRefusal =
        if (ending == Ending.DISMISSED) UnlockRefusal.Dismissed() else UnlockRefusal.Declined()

    /**
     * Whether the prompt names the PC's account: not over the lock screen, where anyone
     * holding the phone can read it, only once the phone is unlocked.
     */
    fun showsAccount(keyguardLocked: Boolean): Boolean = !keyguardLocked
}

internal class EnrollmentComparison : ViewModel() {
    data class Presentation(val pcName: String, val userName: String, val fingerprint: Deferred<String?>)

    var presentation: Presentation? = null
}

/** Shows the biometric prompt for one [UnlockPrompts] request, then closes. */
class UnlockPromptActivity : ComponentActivity() {
    companion object {
        const val EXTRA_ID = "unlock_request"
        private const val LOG_TAG = "NectarLinkUnlock"
    }

    private val comparison by lazy { ViewModelProvider(this)[EnrollmentComparison::class.java] }
    private var fingerprintDialog: AlertDialog? = null
    private var cancelPrompt: (() -> Unit)? = null
    private val main = Handler(Looper.getMainLooper())

    // The request this screen asks about, until its prompt has opened.
    private var waiting: UnlockPrompts.Pending? = null
    private val promptAnyway = Runnable { startPrompt() }
    private var shownAt = 0L
    private var retried = false
    // Waiting for the phone's own unlock, which covers this screen for a while.
    private var dismissingKeyguard = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // A PC usually asks while the phone sits locked: without this the screen opens behind
        // the lock screen, and Android closes the prompt straight away (#929).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) setShowWhenLocked(true)
        comparison.presentation?.let {
            showEnrollmentFingerprint(it)
            return
        }
        val request = UnlockPrompts.pending(intent.getIntExtra(EXTRA_ID, -1))
        // Gone (answered, timed out) or already on screen from the other way in.
        if (request == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            finishOverlay()
            return
        }
        if (!request.showing.compareAndSet(false, true) || request.result.isDone) {
            finishOverlay()
            return
        }
        setTurnScreenOn(true)
        request.close = ::finishOverlay
        cancelPrompt = {
            if (request.end(UnlockPromptRules.Ending.DISMISSED)) request.cancellationSignal.cancel()
        }
        waiting = request
        awaitFocus()
    }

    /**
     * Opens the prompt once this screen has focus. Over the lock screen it gets
     * focus only when it covers it, and a prompt opened before that is closed
     * as soon as it shows; so it waits, but not forever.
     */
    private fun awaitFocus() {
        if (hasWindowFocus()) startPrompt() else main.postDelayed(promptAnyway, UnlockPromptRules.FOCUS_WAIT_MS)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) startPrompt()
    }

    private fun startPrompt() {
        main.removeCallbacks(promptAnyway)
        val request = waiting ?: return
        waiting = null
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) prompt(request)
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun prompt(request: UnlockPrompts.Pending) {
        val title = if (request.enroll) {
            getString(R.string.unlock_enroll_title, request.pcName)
        } else {
            getString(R.string.unlock_request_title, request.pcName)
        }
        val description = when {
            request.confirmed != null -> getString(R.string.linux_unlock_enroll_text)
            request.enroll -> getString(R.string.unlock_enroll_text, request.pcName)
            else -> getString(R.string.unlock_prompt_text)
        }
        val executor = ContextCompat.getMainExecutor(this)
        // Over the lock screen the prompt names the PC only (#929).
        val showsAccount = UnlockPromptRules.showsAccount(UnlockPrompts.keyguardLocked(this))
        val prompt = BiometricPrompt.Builder(this)
            .setTitle(title)
            .apply { if (showsAccount) setSubtitle(getString(R.string.unlock_request_text, request.userName)) }
            .setDescription(description)
            .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
            .setConfirmationRequired(true)
            .setNegativeButton(getString(R.string.action_cancel), executor) { _, _ ->
                end(request, UnlockPromptRules.Ending.REFUSED)
            }
            .build()
        if (request.result.isDone || request.cancellationSignal.isCanceled) {
            request.end(UnlockPromptRules.Ending.DISMISSED)
            finishOverlay()
            return
        }
        shownAt = SystemClock.elapsedRealtime()
        runCatching {
            prompt.authenticate(
                request.crypto,
                request.cancellationSignal,
                executor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        val crypto = result.cryptoObject
                        if (crypto != null) {
                            done(request, crypto)
                        } else {
                            end(request, UnlockPromptRules.Ending.DISMISSED)
                        }
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        val ending = UnlockPromptRules.ending(errorCode)
                        Log.i(LOG_TAG, "prompt ended: $errorCode ($ending)")
                        val retry = UnlockPromptRules.retryAfterUnlock(
                            errorCode,
                            sinceShownMs = SystemClock.elapsedRealtime() - shownAt,
                            keyguardLocked = getSystemService(KeyguardManager::class.java)?.isKeyguardLocked == true,
                            cancelledHere = request.cancellationSignal.isCanceled || request.result.isDone,
                            retriedAlready = retried,
                        )
                        if (retry) dismissKeyguardThenPrompt(request) else end(request, ending)
                    }
                },
            )
        }.onFailure { end(request, UnlockPromptRules.Ending.DISMISSED) }
    }

    /**
     * Asks the phone's owner to unlock the phone first, then opens the prompt
     * again; once per request. A phone unlock that doesn't happen ends it as
     * closed: the owner never saw the prompt to say no to it.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun dismissKeyguardThenPrompt(request: UnlockPrompts.Pending) {
        val keyguard = getSystemService(KeyguardManager::class.java)
        if (keyguard == null) {
            end(request, UnlockPromptRules.Ending.DISMISSED)
            return
        }
        retried = true
        dismissingKeyguard = true
        Log.i(LOG_TAG, "prompt closed over the lock screen; unlocking the phone first")
        keyguard.requestDismissKeyguard(
            this,
            object : KeyguardManager.KeyguardDismissCallback() {
                override fun onDismissSucceeded() {
                    dismissingKeyguard = false
                    if (request.result.isDone || isFinishing) {
                        finishOverlay()
                        return
                    }
                    waiting = request
                    awaitFocus()
                }

                override fun onDismissCancelled() {
                    dismissingKeyguard = false
                    end(request, UnlockPromptRules.Ending.DISMISSED)
                }

                override fun onDismissError() {
                    dismissingKeyguard = false
                    end(request, UnlockPromptRules.Ending.DISMISSED)
                }
            },
        )
    }

    /** Ends [request] without a key, as [how] says, and closes. */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun end(request: UnlockPrompts.Pending, how: UnlockPromptRules.Ending) {
        if (request.end(how)) finishOverlay()
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun done(request: UnlockPrompts.Pending, crypto: BiometricPrompt.CryptoObject) {
        if (!request.result.complete(crypto)) return
        val confirmed = request.confirmed
        if (crypto.signature != null && confirmed != null) {
            // A recreated activity can resume waiting without canceling the phone's confirmation.
            val presentation = EnrollmentComparison.Presentation(
                request.pcName, request.userName, confirmed.asDeferred(),
            )
            comparison.presentation = presentation
            showEnrollmentFingerprint(presentation)
        } else {
            finishOverlay()
        }
    }

    private fun showEnrollmentFingerprint(presentation: EnrollmentComparison.Presentation) {
        lifecycleScope.launch {
            val fingerprint = presentation.fingerprint.await()
            if (isFinishing || isDestroyed) return@launch
            if (fingerprint == null) {
                finishOverlay()
                return@launch
            }
            val message = getString(
                R.string.linux_unlock_confirm_fingerprint, presentation.pcName, presentation.userName,
                fingerprint.chunked(8).joinToString(" "),
            )
            fingerprintDialog = systemDialog()
                .setTitle(R.string.linux_unlock_key_fingerprint)
                .setMessage(message)
                .setPositiveButton(android.R.string.ok, null)
                .setOnDismissListener { finishOverlay() }
                .show()
            fingerprintDialog?.findViewById<TextView>(android.R.id.message)?.setTextIsSelectable(true)
        }
    }

    override fun onStop() {
        super.onStop()
        // The phone's own unlock covers this screen for a moment; its callback decides.
        if (comparison.presentation == null && !isFinishing && !dismissingKeyguard) {
            cancelPrompt?.invoke()
            finishOverlay()
        }
    }

    override fun onDestroy() {
        main.removeCallbacks(promptAnyway)
        // Gone without an answer (the system closed it): the PC hears no now, not after its timeout.
        if (comparison.presentation == null) cancelPrompt?.invoke()
        fingerprintDialog?.setOnDismissListener(null)
        fingerprintDialog?.dismiss()
        super.onDestroy()
    }
}
