// SPDX-License-Identifier: GPL-3.0-or-later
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
import app.nectarlink.android.R
import app.nectarlink.android.ui.systemDialog
import app.nectarlink.core.LinuxUnlockAttempt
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
    }

    private val pending = ConcurrentHashMap<Int, Pending>()
    // A task can remain in Recents across process restarts.
    private val ids = AtomicInteger(Random.nextInt(Int.MAX_VALUE / 2))

    internal fun pending(id: Int): Pending? = pending[id]

    /**
     * Asks, and waits up to [timeoutMs]: the cipher, now authorized for one use, or null when
     * the owner declined or didn't answer.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    fun ask(context: Context, pcName: String, userName: String, enroll: Boolean, cipher: Cipher, timeoutMs: Long): Cipher? =
        ask(context, Pending(pcName, userName, enroll, BiometricPrompt.CryptoObject(cipher), null), timeoutMs)?.cipher

    @RequiresApi(Build.VERSION_CODES.R)
    fun askToSign(
        context: Context,
        pcName: String,
        userName: String,
        signature: Signature,
        timeoutMs: Long,
        attempt: LinuxUnlockAttempt?,
        confirmed: CompletableFuture<String?>? = null,
    ): Signature? = ask(
        context,
        Pending(pcName, userName, confirmed != null, BiometricPrompt.CryptoObject(signature), confirmed),
        timeoutMs,
        attempt,
    )?.signature

    @RequiresApi(Build.VERSION_CODES.R)
    private fun ask(
        context: Context,
        request: Pending,
        timeoutMs: Long,
        attempt: LinuxUnlockAttempt? = null,
    ): BiometricPrompt.CryptoObject? {
        if (attempt?.isCancelled() == true) return null
        val id = ids.incrementAndGet()
        pending[id] = request
        try {
            show(context, id, request)
            if (attempt == null) return runCatching { request.result.get(timeoutMs, TimeUnit.MILLISECONDS) }.getOrNull()
            // This runs on the core's thread, inside its call into the app. Waiting for
            // cancellation is a call back into the core: made from this thread, the
            // bridge finished it by detaching the thread from Java while the outer
            // call was still running here, and Android aborted the app (#629). So
            // the wait happens on a thread of the app's own.
            return runBlocking(Dispatchers.IO) {
                withTimeoutOrNull(timeoutMs) { awaitUnlockResult(request.result, attempt::waitCancelled) }
            }
        } finally {
            pending.remove(id)
            if (request.result.complete(null)) {
                Handler(Looper.getMainLooper()).post {
                    request.cancellationSignal.cancel()
                    request.close?.invoke()
                }
            }
            runCatching { NotificationManagerCompat.from(context).cancel(TAG, id) }
        }
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun show(context: Context, id: Int, request: Pending) {
        // Give each request its own task so an open comparison can't intercept the next prompt.
        val open = Intent(context, UnlockPromptActivity::class.java)
            .setData(Uri.fromParts("nectarlink-unlock", id.toString(), null))
            .putExtra(UnlockPromptActivity.EXTRA_ID, id)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NEW_DOCUMENT or Intent.FLAG_ACTIVITY_NO_ANIMATION)
        if (request.confirmed == null) open.addFlags(Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS)
        // Straight to the prompt when Android lets this app open a screen now (the app is in
        // front, may display over other apps, or is the PC's companion app); the notification
        // otherwise. Android drops a blocked start silently, so when it may well have worked the
        // notification waits a moment and only comes if the prompt didn't show.
        runCatching { context.startActivity(open) }
        if (Settings.canDrawOverlays(context)) {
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
    private fun notify(context: Context, id: Int, request: Pending, open: Intent) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        createChannel(context)
        val tap = PendingIntent.getActivity(context, id, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val title = if (request.enroll) {
            context.getString(R.string.unlock_enroll_title, request.pcName)
        } else {
            context.getString(R.string.unlock_request_title, request.pcName)
        }
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(context.getString(R.string.unlock_request_text, request.userName))
            .setContentIntent(tap)
            .setFullScreenIntent(tap, true)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .build()
        runCatching { NotificationManagerCompat.from(context).notify(TAG, id, notification) }
    }
}

/**
 * When [UnlockPromptActivity] retries its prompt behind the phone's own unlock
 * (#929). Some lock screens close a biometric prompt opened over them at once
 * with `BIOMETRIC_ERROR_CANCELED`; asking Android to dismiss the lock screen
 * first costs the user a phone unlock, but beats a prompt that never stays.
 */
internal object UnlockPromptRules {
    /** `BiometricPrompt.BIOMETRIC_ERROR_CANCELED`: the system closed the prompt. */
    const val ERROR_CANCELED = 5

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
            finish()
            return
        }
        if (!request.showing.compareAndSet(false, true) || request.result.isDone) {
            finish()
            return
        }
        setTurnScreenOn(true)
        request.close = ::finish
        cancelPrompt = {
            if (!request.result.isDone) {
                request.cancellationSignal.cancel()
                request.result.complete(null)
            }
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
        val prompt = BiometricPrompt.Builder(this)
            .setTitle(title)
            .setSubtitle(getString(R.string.unlock_request_text, request.userName))
            .setDescription(description)
            .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
            .setConfirmationRequired(true)
            .setNegativeButton(getString(R.string.action_cancel), executor) { _, _ -> done(request, null) }
            .build()
        if (request.result.isDone || request.cancellationSignal.isCanceled) {
            request.result.complete(null)
            finish()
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
                        done(request, result.cryptoObject)
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        Log.i(LOG_TAG, "prompt ended: $errorCode")
                        val retry = UnlockPromptRules.retryAfterUnlock(
                            errorCode,
                            sinceShownMs = SystemClock.elapsedRealtime() - shownAt,
                            keyguardLocked = getSystemService(KeyguardManager::class.java)?.isKeyguardLocked == true,
                            cancelledHere = request.cancellationSignal.isCanceled || request.result.isDone,
                            retriedAlready = retried,
                        )
                        if (retry) dismissKeyguardThenPrompt(request) else done(request, null)
                    }
                },
            )
        }.onFailure { done(request, null) }
    }

    /**
     * Asks the phone's owner to unlock the phone first, then opens the prompt
     * again; once per request. Giving up on the phone's unlock declines.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun dismissKeyguardThenPrompt(request: UnlockPrompts.Pending) {
        val keyguard = getSystemService(KeyguardManager::class.java)
        if (keyguard == null) {
            done(request, null)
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
                        finish()
                        return
                    }
                    waiting = request
                    awaitFocus()
                }

                override fun onDismissCancelled() {
                    dismissingKeyguard = false
                    done(request, null)
                }

                override fun onDismissError() {
                    dismissingKeyguard = false
                    done(request, null)
                }
            },
        )
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun done(request: UnlockPrompts.Pending, crypto: BiometricPrompt.CryptoObject?) {
        if (!request.result.complete(crypto)) return
        val confirmed = request.confirmed
        if (crypto?.signature != null && confirmed != null) {
            // A recreated activity can resume waiting without canceling the phone's confirmation.
            val presentation = EnrollmentComparison.Presentation(
                request.pcName, request.userName, confirmed.asDeferred(),
            )
            comparison.presentation = presentation
            showEnrollmentFingerprint(presentation)
        } else {
            finish()
        }
    }

    private fun showEnrollmentFingerprint(presentation: EnrollmentComparison.Presentation) {
        lifecycleScope.launch {
            val fingerprint = presentation.fingerprint.await()
            if (isFinishing || isDestroyed) return@launch
            if (fingerprint == null) {
                finish()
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
                .setOnDismissListener { finish() }
                .show()
            fingerprintDialog?.findViewById<TextView>(android.R.id.message)?.setTextIsSelectable(true)
        }
    }

    override fun onStop() {
        super.onStop()
        // The phone's own unlock covers this screen for a moment; its callback decides.
        if (comparison.presentation == null && !isFinishing && !dismissingKeyguard) {
            cancelPrompt?.invoke()
            finish()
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
