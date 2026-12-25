// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.content.edit
import app.nectarlink.core.UnlockRefusal
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.GCMParameterSpec

/**
 * The phone's half of unlocking a PC (docs/adr/0009-unlock-with-phone.md): one AES-256-GCM
 * key in Android Keystore per PC and Windows user. It never leaves the secure hardware,
 * every single use needs a strong biometric, and it's invalidated when a fingerprint is
 * added. It wraps the PC's key `K`; the PC keeps the result and sends it back for each
 * unlock.
 *
 * Wrapped format: version byte `1`, the 12-byte GCM IV, then the ciphertext and tag.
 */
object UnlockKeys {
    private const val STORE = "AndroidKeyStore"
    private const val PREFIX = "nl-unlock-"

    /** Which key is in use where it was set up again: the first one's alias to the present one's. */
    private const val PREFS = "unlock_keys"

    /** In [PREFS]: StrongBox made a key here that then couldn't read what it wrapped (#1734). */
    private const val NO_STRONGBOX = "strongbox_unreadable"
    private const val FORMAT: Byte = 1
    private const val IV_LEN = 12
    private const val TAG_BITS = 128
    private const val LOG_TAG = "NectarLinkUnlock"

    /** The key it's about is gone: added fingerprint, cleared data, wrong format. */
    class KeyGone : Exception()

    /** Whether this phone can keep keys behind a strong biometric (Android 11 and later). */
    fun supported(context: Context): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            context.getSystemService(BiometricManager::class.java)
                ?.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    private fun hash(s: String): String =
        MessageDigest.getInstance("SHA-256").digest(s.toByteArray()).take(8).joinToString("") { "%02x".format(it) }

    private fun pcPrefix(pc: String) = PREFIX + hash(pc) + "-"

    private fun alias(pc: String, user: String) = pcPrefix(pc) + hash(user)

    private fun keyStore(): KeyStore = KeyStore.getInstance(STORE).apply { load(null) }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The alias of the key the PC's copy was wrapped with: [base], unless it was set up again. */
    private fun activeAlias(context: Context, base: String): String = prefs(context).getString(base, null) ?: base

    /** Whether [alias] is [base] or a later set-up's key for the same PC and user. */
    internal fun isFor(base: String, alias: String): Boolean = alias == base || alias.startsWith("$base.")

    /** A key not in use yet: [confirm] it once its cipher wrapped the PC's key, or [discard] it. */
    class NewKey internal constructor(val cipher: Cipher, internal val base: String, internal val alias: String)

    /**
     * A fresh key for [pc] and [user] beside any earlier one, which works until this is
     * [confirm]ed, and a cipher ready to wrap with it once the owner's biometric
     * authorizes it.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    fun newWrapCipher(context: Context, pc: String, user: String): NewKey {
        val base = alias(pc, user)
        val store = keyStore()
        // Left by a set-up that never finished.
        val active = activeAlias(context, base)
        store.aliases().toList().filter { isFor(base, it) && it != active }.forEach { runCatching { store.deleteEntry(it) } }
        val alias = "$base.${java.util.UUID.randomUUID()}"
        val (cipher, strongBox) = strongBoxOrNot(
            tryStrongBox = !prefs(context).getBoolean(NO_STRONGBOX, false),
            make = { strongBox ->
                val key = generate(store, alias, strongBox)
                Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key) }
            },
            strongBoxFailed = { e ->
                Log.w(LOG_TAG, "StrongBox refused the unlock key, trying the regular key storage", e)
                runCatching { store.deleteEntry(alias) }
            },
        )
        Log.i(LOG_TAG, if (strongBox) "unlock key made in StrongBox" else "unlock key made in the regular key storage")
        return NewKey(cipher, base, alias)
    }

    /** [key] wrapped the PC's key: it's the one in use from now on, and the earlier one goes. */
    fun confirm(context: Context, key: NewKey) {
        val before = activeAlias(context, key.base)
        prefs(context).edit(commit = true) { putString(key.base, key.alias) }
        runCatching { keyStore().deleteEntry(before) }
    }

    /** The set-up ended without the owner's yes: an earlier key goes on working. */
    fun discard(key: NewKey) {
        runCatching { keyStore().deleteEntry(key.alias) }
    }

    /**
     * What [make] gives with StrongBox, or without it when that fails in any way:
     * some keystores throw `ProviderException` or `KeyStoreException` instead of
     * `StrongBoxUnavailableException`, or make the key and then refuse it (#578).
     * The second value says whether StrongBox made it. Throws what the regular
     * key storage threw when that fails too. Without [tryStrongBox], only the
     * regular key storage is asked.
     */
    internal fun <T> strongBoxOrNot(
        tryStrongBox: Boolean = true,
        make: (strongBox: Boolean) -> T,
        strongBoxFailed: (Exception) -> Unit,
    ): Pair<T, Boolean> {
        if (!tryStrongBox) return make(false) to false
        val first = try {
            return make(true) to true
        } catch (e: Exception) {
            strongBoxFailed(e)
            e
        }
        return try {
            make(false) to false
        } catch (e: Exception) {
            e.addSuppressed(first)
            throw e
        }
    }

    /**
     * Returns [key] when [isEnforced] confirms the hardware enforces its user-authentication
     * requirement; otherwise runs [onRefused] to remove the key and throws [UnlockRefusal.Unsupported].
     */
    internal fun <T> requireHardwareEnforced(
        key: T,
        onRefused: () -> Unit,
        isEnforced: (T) -> Boolean,
    ): T {
        val enforced = try {
            isEnforced(key)
        } catch (e: Exception) {
            onRefused()
            throw e
        }
        if (!enforced) {
            onRefused()
            throw UnlockRefusal.Unsupported()
        }
        return key
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun generate(store: KeyStore, alias: String, strongBox: Boolean): SecretKey {
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(true)
            // 0: every use needs its own biometric, through BiometricPrompt's CryptoObject.
            .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
            .setInvalidatedByBiometricEnrollment(true)
            .setIsStrongBoxBacked(strongBox)
            .build()
        val key = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).run {
            init(spec)
            generateKey()
        }
        return requireHardwareEnforced(key, onRefused = { runCatching { store.deleteEntry(alias) } }) { generated ->
            val info = SecretKeyFactory.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE)
                .getKeySpec(generated, KeyInfo::class.java) as KeyInfo
            info.isUserAuthenticationRequirementEnforcedBySecureHardware
        }
    }

    /** What the PC keeps, from a cipher the owner authorized and the key it wrapped. */
    fun wrapped(cipher: Cipher, ciphertext: ByteArray): ByteArray = byteArrayOf(FORMAT) + cipher.iv + ciphertext

    /**
     * A cipher ready to unwrap [wrapped] for [pc] and [user] once the owner's biometric
     * authorizes it. Throws [KeyGone] when the key isn't there or can't be used any more
     * (and deletes what's left of it).
     */
    @RequiresApi(Build.VERSION_CODES.R)
    fun unwrapCipher(context: Context, pc: String, user: String, wrapped: ByteArray): Cipher {
        if (wrapped.size <= 1 + IV_LEN || wrapped[0] != FORMAT) throw KeyGone()
        val alias = activeAlias(context, alias(pc, user))
        val store = keyStore()
        val key = store.getKey(alias, null) as? SecretKey ?: throw KeyGone()
        return try {
            Cipher.getInstance("AES/GCM/NoPadding").apply {
                init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, wrapped, 1, IV_LEN))
            }
        } catch (_: KeyPermanentlyInvalidatedException) {
            store.deleteEntry(alias)
            throw KeyGone()
        }
    }

    /**
     * The owner said yes and the key still didn't open the PC's copy. Some phones' StrongBox
     * wraps a key and then refuses its own result every time (#1734), so when it holds this
     * key, the next set-up uses the regular key storage. The key stays: a copy that changed
     * on the PC looks the same from here.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    fun unwrapFailed(context: Context, pc: String, user: String, error: Throwable) {
        Log.w(LOG_TAG, "the unlock key didn't open the PC's copy", error)
        if (error !is AEADBadTagException) return
        val inStrongBox = runCatching {
            val key = keyStore().getKey(activeAlias(context, alias(pc, user)), null) as SecretKey
            maybeInStrongBox(key)
        }.getOrDefault(false)
        if (!inStrongBox) return
        Log.w(LOG_TAG, "the next set-up uses the regular key storage instead of StrongBox")
        prefs(context).edit(commit = true) { putBoolean(NO_STRONGBOX, true) }
    }

    /** Whether StrongBox holds [key]; Android 11 can't say, so there it may. */
    private fun maybeInStrongBox(key: SecretKey): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return true
        val info = SecretKeyFactory.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE)
            .getKeySpec(key, KeyInfo::class.java) as KeyInfo
        return info.securityLevel == KeyProperties.SECURITY_LEVEL_STRONGBOX
    }

    /** The wrapped key's ciphertext, past the format byte and IV. */
    fun ciphertext(wrapped: ByteArray): ByteArray = wrapped.copyOfRange(1 + IV_LEN, wrapped.size)

    /** Deletes the key for [pc] and [user], or every key for [pc]. */
    fun forget(context: Context, pc: String, user: String?) {
        val ours = { name: String -> if (user != null) isFor(alias(pc, user), name) else name.startsWith(pcPrefix(pc)) }
        runCatching {
            val store = keyStore()
            store.aliases().toList().filter(ours).forEach(store::deleteEntry)
        }
        prefs(context).edit(commit = true) { prefs(context).all.keys.filter(ours).forEach { remove(it) } }
    }
}
