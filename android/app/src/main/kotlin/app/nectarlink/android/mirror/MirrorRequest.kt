// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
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
     * asking its user for it (its app windows, #1061). Never shown, so not in the intent.
     */
    val noPrompt: Boolean = false,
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

    companion object {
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

    fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_mirror_requests), NotificationManager.IMPORTANCE_HIGH),
        )
    }

    /**
     * Shows the request; false if it couldn't be shown: notifications are off for the
     * app and it isn't in front, where the consent screen opens by itself.
     */
    fun show(context: Context, request: MirrorRequest, pcName: String): Boolean {
        val notifications = ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
        val name = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val activityIntent = request.toIntent(Intent(context, MirrorConsentActivity::class.java))
            .putExtra("pcName", name)
            .addFlags(CONSENT_INTENT_FLAGS)
        val open = PendingIntent.getActivity(
            context,
            request.pcId.hashCode(),
            activityIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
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
            .setContentText(
                context.getString(if (request.soundOnly) R.string.mirror_request_text_sound else R.string.mirror_request_text),
            )
            .setContentIntent(open)
            .setAutoCancel(true)
            .setTimeoutAfter(REQUEST_TIMEOUT_MS)
            // Not a call: a request the user answers (calls are the only CATEGORY_CALL).
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .build()
        val posted = notifications && runCatching {
            createChannel(context)
            NotificationManagerCompat.from(context).notify(TAG, request.pcId.hashCode(), notification)
        }.isSuccess
        val am = context.getSystemService(android.app.ActivityManager::class.java)
        val inForeground = am?.runningAppProcesses?.any {
            it.pid == android.os.Process.myPid() &&
                it.importance == android.app.ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
        } == true
        // Opened without a tap: the screen-only request still asks (see MirrorConsentActivity).
        val opened = inForeground &&
            runCatching { context.startActivity(Intent(activityIntent).putExtra(OPENED_UNASKED, true)) }.isSuccess
        return posted || opened
    }

    fun dismiss(context: Context, pcId: String) {
        NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode())
    }

    /** A request nobody answered goes away after a while. */
    private const val REQUEST_TIMEOUT_MS = 2 * 60 * 1000L

    /** Set when the request opened by itself because NectarLink was on screen, not from a tap. */
    internal const val OPENED_UNASKED = "openedUnasked"

    internal const val CONSENT_INTENT_FLAGS =
        Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS
}

/**
 * Shows Android's screen capture prompt for a PC's request, then starts
 * sharing. A PC that wants the sound too first gets the permission asked
 * for (once; without it, the screen is shared alone).
 */
class MirrorConsentActivity : ComponentActivity() {
    private var request: MirrorRequest? = null
    private var prompting = false
    private var explanation: AlertDialog? = null

    private val sound = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        // Only the sound was asked for, and it can't be captured without this.
        if (!granted && request?.soundOnly == true) finishOverlay() else askForScreen()
    }

    private val prompt = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val data = result.data
        val asked = request
        if (result.resultCode == Activity.RESULT_OK && data != null && asked != null) {
            MirrorService.start(this, asked, result.resultCode, data)
        }
        finishOverlay()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        request = MirrorRequest.of(intent)
        val asked = request ?: return finishOverlay()
        MirrorRequests.dismiss(this, asked.pcId)
        prompting = savedInstanceState?.getBoolean("prompting") == true
        if (prompting) return
        if (asked.audio) {
            val name = intent.getStringExtra("pcName") ?: getString(R.string.your_pc)
            explanation = systemDialog()
                .setTitle(getString(if (asked.soundOnly) R.string.mirror_request_title_sound else R.string.mirror_request_title_both, name))
                .setMessage(if (asked.soundOnly) R.string.mirror_request_explain_sound else R.string.mirror_request_text_both)
                .setPositiveButton(R.string.disclosure_continue) { _, _ -> begin(asked) }
                .setNegativeButton(R.string.action_cancel) { _, _ -> finishOverlay() }
                .setOnCancelListener { finishOverlay() }
                .show()
        } else if (intent.getBooleanExtra(MirrorRequests.OPENED_UNASKED, false)) {
            // With Elevated, Android may share the screen without its own prompt, so
            // a request that opened by itself asks here instead of starting at once.
            val name = intent.getStringExtra("pcName") ?: getString(R.string.your_pc)
            explanation = systemDialog()
                .setTitle(getString(R.string.mirror_request_title, name))
                .setPositiveButton(R.string.action_allow) { _, _ -> begin(asked) }
                .setNegativeButton(R.string.action_cancel) { _, _ -> finishOverlay() }
                .setOnCancelListener { finishOverlay() }
                .show()
        } else begin(asked)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putBoolean("prompting", prompting)
        super.onSaveInstanceState(outState)
    }

    override fun onDestroy() {
        explanation?.dismiss()
        super.onDestroy()
    }

    private fun begin(asked: MirrorRequest) {
        prompting = true
        val wantsSound = asked.audio && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED
        if (wantsSound) sound.launch(Manifest.permission.RECORD_AUDIO) else askForScreen()
    }

    private fun askForScreen() {
        prompt.launch(getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent())
    }
}
