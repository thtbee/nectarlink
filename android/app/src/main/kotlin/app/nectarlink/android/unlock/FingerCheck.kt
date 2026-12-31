// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import android.content.Context
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.widget.Toast
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import java.security.Signature

/**
 * Lets one signature through for one touch of a finger ([PromptKeys]).
 *
 * A finger and never a face: a face counts as soon as the owner looks at the phone, and Android's
 * Confirm button after it can be pressed by a computer with debugging access. Whether debugging is
 * on doesn't tell who can do that: a program once started that way goes on after it's turned off.
 */
internal object FingerCheck {
    /** Android's own question would take a face or an iris on this phone too, and can't be told not to. */
    private fun takesMoreThanFingers(context: Context): Boolean =
        listOf(PackageManager.FEATURE_FACE, PackageManager.FEATURE_IRIS).any(context.packageManager::hasSystemFeature)

    /** Whether a finger can be asked for here: one is set up, and Android counts it as strong. */
    fun supported(context: Context): Boolean =
        UnlockKeys.supported(context) && (!takesMoreThanFingers(context) || hasFinger(context))

    /** Whether only the sensor waits, so the app itself has to say what the finger is for. */
    @RequiresApi(Build.VERSION_CODES.R)
    fun sensorOnly(context: Context): Boolean = takesMoreThanFingers(context)

    // The old fingerprint calls are the only ones that ask for nothing but a finger.
    @Suppress("DEPRECATION")
    private fun hasFinger(context: Context): Boolean = runCatching {
        val sensor = context.getSystemService(android.hardware.fingerprint.FingerprintManager::class.java)
        sensor.isHardwareDetected && sensor.hasEnrolledFingerprints()
    }.getOrDefault(false)

    /**
     * Asks for the finger, with [title] and [text] where Android shows a question of its own.
     * [onAnswer] gets [signature], good for one use, or null when it was turned down, failed or
     * closed. [cancel] takes the question away.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    fun ask(
        context: Context,
        title: String,
        text: String,
        signature: Signature,
        cancel: CancellationSignal,
        onAnswer: (Signature?) -> Unit,
    ) {
        runCatching {
            if (takesMoreThanFingers(context)) {
                askSensor(context, signature, cancel, onAnswer)
            } else {
                askAndroid(context, title, text, signature, cancel, onAnswer)
            }
        }.onFailure { onAnswer(null) }
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun askAndroid(
        context: Context,
        title: String,
        text: String,
        signature: Signature,
        cancel: CancellationSignal,
        onAnswer: (Signature?) -> Unit,
    ) {
        val executor = ContextCompat.getMainExecutor(context)
        BiometricPrompt.Builder(context)
            .setTitle(title)
            .setDescription(text)
            .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
            .setNegativeButton(context.getString(R.string.action_cancel), executor) { _, _ -> onAnswer(null) }
            .build()
            .authenticate(
                BiometricPrompt.CryptoObject(signature),
                cancel,
                executor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) =
                        onAnswer(result.cryptoObject?.signature)

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) = onAnswer(null)
                },
            )
    }

    @Suppress("DEPRECATION")
    private fun askSensor(context: Context, signature: Signature, cancel: CancellationSignal, onAnswer: (Signature?) -> Unit) {
        val sensor = context.getSystemService(android.hardware.fingerprint.FingerprintManager::class.java)
        sensor.authenticate(
            android.hardware.fingerprint.FingerprintManager.CryptoObject(signature),
            cancel,
            0,
            object : android.hardware.fingerprint.FingerprintManager.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: android.hardware.fingerprint.FingerprintManager.AuthenticationResult) =
                    onAnswer(result.cryptoObject?.signature)

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                    // Such as too many tries: nothing else would say it. Not when it was closed.
                    if (errorCode != BiometricPrompt.BIOMETRIC_ERROR_CANCELED &&
                        errorCode != BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED && !errString.isNullOrBlank()
                    ) {
                        Toast.makeText(context, errString, Toast.LENGTH_LONG).show()
                    }
                    onAnswer(null)
                }
            },
            null,
        )
    }
}
