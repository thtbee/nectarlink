// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
import app.nectarlink.android.R
import app.nectarlink.android.notifications.questionUri
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.ui.settings.openOverlaySettings
import app.nectarlink.android.ui.systemDialog
import app.nectarlink.core.PhoneScreenStop
import kotlinx.coroutines.launch

/**
 * Another phone or tablet asks for this one's screen: Allow or Not now, then Android's own
 * question, then [PhoneScreenService]. The only way to a yes: a tap on this phone, for this one
 * question. A tap another device just made here isn't one ([PcInput.answeredByPc]).
 */
class PhoneScreenAskActivity : ComponentActivity() {
    private var ask = -1L
    /** The yes was given and Android asks. */
    private var allowed = false
    private var dialog: AlertDialog? = null

    private val prompt = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val data = result.data
        val question = PhoneScreenShare.question(ask)
        if (result.resultCode != Activity.RESULT_OK || data == null) {
            PhoneScreenShare.end(this, ask, PhoneScreenStop.REFUSED)
        } else if (question != null) {
            PhoneScreenService.start(this, question, result.resultCode, data)
        }
        finishOverlay()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        ask = intent.getLongExtra(EXTRA_ASK, -1)
        val question = PhoneScreenShare.question(ask) ?: return finishOverlay()
        allowed = savedInstanceState?.getBoolean(ALLOWED) == true
        // Taken back, or the phone was locked: nothing is left to answer.
        lifecycleScope.launch {
            PhoneScreenShare.state.collect { if (it.question?.ask != ask) finishOverlay() }
        }
        if (allowed) return
        if (savedInstanceState == null && intent.getBooleanExtra(EXTRA_ALLOW, false)) {
            // The question stays up when it wasn't this phone's owner who tapped.
            if (PcInput.answeredByPc(this)) finishOverlay() else allow()
            return
        }
        show(question)
    }

    private fun show(question: PhoneScreenShare.Question) {
        dialog = systemDialog()
            .setTitle(PhoneScreenShare.title(this, question))
            .setMessage(R.string.phone_screen_ask_text)
            .setPositiveButton(R.string.action_allow) { _, _ -> if (PcInput.answeredByPc(this)) finishOverlay() else allow() }
            .setNegativeButton(R.string.action_not_now) { _, _ -> refuse() }
            .setOnCancelListener { refuse() }
            .apply {
                // The question stays open, and is up again when they come back.
                if (PhoneScreenShare.offersSign(this@PhoneScreenAskActivity, question)) {
                    setNeutralButton(R.string.phone_screen_add_sign) { _, _ -> openOverlaySettings(this@PhoneScreenAskActivity) }
                }
            }
            .create().apply {
                // Nothing may lie over Allow and pass a tap meant for something else through to it.
                window?.decorView?.filterTouchesWhenObscured = true
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) runCatching { window?.setHideOverlayWindows(true) }
                show()
                // A touch beside it was likely meant for what was there before: only Back and Not now are a no.
                setCanceledOnTouchOutside(false)
                getButton(AlertDialog.BUTTON_POSITIVE)?.apply {
                    filterTouchesWhenObscured = true
                    // Nor is a tap a yes that was on its way as the question came up.
                    isEnabled = false
                    postDelayed({ isEnabled = true }, MirrorRequests.YES_AFTER_MS)
                }
            }
    }

    override fun onResume() {
        super.onResume()
        if (allowed || isFinishing || dialog?.isShowing != false) return
        PhoneScreenShare.question(ask)?.let(::show)
    }

    private fun refuse() {
        PhoneScreenShare.end(this, ask, PhoneScreenStop.REFUSED)
        finishOverlay()
    }

    private fun allow() {
        allowed = true
        PhoneScreenShare.dismissQuestion(this)
        lifecycleScope.launch {
            // The core says whether it still counts: open, unlocked, and this very question.
            if (PhoneScreenShare.link(this@PhoneScreenAskActivity)?.answer?.invoke(ask, true) == true) askAndroid() else finishOverlay()
        }
    }

    private fun askAndroid() {
        val manager = getSystemService(MediaProjectionManager::class.java)
        // The whole screen: a single app's picture wouldn't be where a finger lands.
        val capture = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
        } else {
            manager.createScreenCaptureIntent()
        }
        try {
            prompt.launch(capture)
        } catch (e: ActivityNotFoundException) {
            // Some phones come without Android's prompt, or have it turned off (#1711).
            Log.w(TAG, "this phone has no screen capture prompt", e)
            Toast.makeText(applicationContext, R.string.phone_screen_no_prompt, Toast.LENGTH_LONG).show()
            PhoneScreenShare.end(this, ask, PhoneScreenStop.FAILED)
            finishOverlay()
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putBoolean(ALLOWED, allowed)
        super.onSaveInstanceState(outState)
    }

    override fun onDestroy() {
        dialog?.dismiss()
        super.onDestroy()
    }

    internal companion object {
        private const val TAG = "PhoneScreen"
        private const val EXTRA_ASK = "ask"
        private const val EXTRA_ALLOW = "allow"
        private const val ALLOWED = "allowed"

        /** Opens question [ask]; [allow]: its notification's Allow was tapped. */
        fun intent(context: Context, ask: Long, allow: Boolean): Intent =
            Intent(context, PhoneScreenAskActivity::class.java)
                // A screen of its own for each question: Android would bring an older one's back.
                .setData(questionUri("phone-screen", ask.toString()))
                .putExtra(EXTRA_ASK, ask)
                .putExtra(EXTRA_ALLOW, allow)
                .addFlags(MirrorRequests.CONSENT_INTENT_FLAGS)
    }
}
