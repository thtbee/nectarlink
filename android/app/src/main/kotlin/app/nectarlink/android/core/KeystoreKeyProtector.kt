// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import app.nectarlink.android.diag.Crashes
import app.nectarlink.core.KeyProtector
import app.nectarlink.core.NectarlinkException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Encrypts the device's identity key with an AES-GCM key that lives in the
 * Android Keystore and can't be exported. Format: 12-byte IV, then the
 * ciphertext with its tag.
 */
class KeystoreKeyProtector internal constructor(
    private val onFatal: (String, VirtualMachineError) -> Unit = { _, _ -> },
    private val secretKey: () -> SecretKey = ::loadOrCreateKey,
) : KeyProtector {
    constructor(context: Context) : this(
        onFatal = context.applicationContext.let { appContext ->
            { what, error -> Crashes.fatal(appContext, what, error) }
        },
    )

    override fun protect(plaintext: ByteArray): ByteArray = guard("KeystoreKeyProtector.protect") {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, secretKey())
        val iv = cipher.iv
        require(iv.size == IV_LENGTH) { "unexpected IV length: ${iv.size}" }
        val out = ByteArray(IV_LENGTH + cipher.getOutputSize(plaintext.size))
        iv.copyInto(out)
        val written = cipher.doFinal(plaintext, 0, plaintext.size, out, IV_LENGTH)
        val total = IV_LENGTH + written
        if (total == out.size) out else out.copyOf(total)
    }

    override fun unprotect(ciphertext: ByteArray): ByteArray = guard("KeystoreKeyProtector.unprotect") {
        require(ciphertext.size > IV_LENGTH) { "protected key is too short" }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, secretKey(), GCMParameterSpec(TAG_BITS, ciphertext, 0, IV_LENGTH))
        cipher.doFinal(ciphertext, IV_LENGTH, ciphertext.size - IV_LENGTH)
    }

    /** Records [error] from [what] with [onFatal], which must not get in the way of throwing it on. */
    private fun fatal(what: String, error: VirtualMachineError): VirtualMachineError {
        try {
            onFatal(what, error)
        } catch (_: Throwable) {
            // The heap may be full: the error itself matters more.
        }
        return error
    }

    /** Reports Keystore failures to the core as errors instead of crashing. */
    private inline fun guard(what: String, block: () -> ByteArray): ByteArray = try {
        block()
    } catch (e: VirtualMachineError) {
        throw fatal(what, e)
    } catch (e: Throwable) {
        throw NectarlinkException.Internal("keystore: ${e.javaClass.simpleName}: ${e.message}")
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "nectarlink.identity.v1"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_LENGTH = 12
        const val TAG_BITS = 128

        // One at a time, across instances (each core start makes one): two first
        // calls would each make a key under the same alias, and what the first
        // one sealed could never be opened again.
        fun loadOrCreateKey(): SecretKey = synchronized(KeystoreKeyProtector::class.java) {
            val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
            (store.getKey(ALIAS, null) as? SecretKey)?.let { return@synchronized it }
            val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
            generator.init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generator.generateKey()
        }
    }
}
