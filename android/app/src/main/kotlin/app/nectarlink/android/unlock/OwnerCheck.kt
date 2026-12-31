// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import app.nectarlink.android.R

/**
 * Says that the phone's owner showed it's them a moment ago, with a fingerprint or face Android
 * counts as strong. Only [ask] makes one, and only after that: a tap can be sent to a phone from
 * elsewhere (a PC that controls it, adb), a finger can't.
 */
internal class OwnerCheck private constructor() {
    companion object {
        /**
         * Android's own question, with [title] and [subtitle]. [onAnswer] gets the check, or null when it
         * was turned down, failed or closed. [cancel] takes the question away. Never the phone's PIN:
         * that can be typed from elsewhere too.
         */
        @RequiresApi(Build.VERSION_CODES.R)
        fun ask(
            context: Context,
            title: String,
            subtitle: String,
            cancel: CancellationSignal,
            onAnswer: (OwnerCheck?) -> Unit,
        ) {
            val executor = ContextCompat.getMainExecutor(context)
            val prompt = BiometricPrompt.Builder(context)
                .setTitle(title)
                .setSubtitle(subtitle)
                .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
                .setConfirmationRequired(true)
                .setNegativeButton(context.getString(R.string.action_cancel), executor) { _, _ -> onAnswer(null) }
                .build()
            runCatching {
                prompt.authenticate(
                    cancel,
                    executor,
                    object : BiometricPrompt.AuthenticationCallback() {
                        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) =
                            onAnswer(OwnerCheck())

                        override fun onAuthenticationError(errorCode: Int, errString: CharSequence) = onAnswer(null)
                    },
                )
            }.onFailure { onAnswer(null) }
        }
    }
}
