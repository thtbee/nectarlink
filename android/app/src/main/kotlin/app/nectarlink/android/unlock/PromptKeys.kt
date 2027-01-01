// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import androidx.annotation.RequiresApi
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.util.UUID

/** The keys that sign this phone's Yes to a PC's administrator prompts, one for each PC. */
internal interface YesKeys {
    /** A new key for [pcId], not in use yet: its public half, an uncompressed P-256 point. */
    fun make(pcId: String): ByteArray

    /** [pcId] took the key [make] gave: it's the one from now on. */
    fun keep(pcId: String)

    /** [pcId] didn't take it. One it took before goes on working. */
    fun drop(pcId: String)

    /** [pcId] isn't paired any more. */
    fun forget(pcId: String)
}

/**
 * [YesKeys] in Android's keystore. Such a key never leaves the phone's secure hardware, takes a
 * strong biometric for every single use, and is gone once a fingerprint is added. The PC keeps the
 * public half and checks each Yes with it.
 */
internal class PromptKeys(context: Context) : YesKeys {
    private val prefs = context.applicationContext.getSharedPreferences("admin_prompt_keys", Context.MODE_PRIVATE)

    /** Made while a code is typed: the alias and the public half. A second code of one setup uses it again. */
    private val waiting = mutableMapOf<String, Pair<String, ByteArray>>()

    private fun prefix(pcId: String) = "nl-admin-prompt-$pcId-"

    private fun store(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    /** Deletes the keys of [pcId] that aren't [kept]. */
    private fun clear(pcId: String, vararg kept: String?) {
        runCatching {
            val store = store()
            store.aliases().toList().filter { it.startsWith(prefix(pcId)) && it !in kept }
                .forEach { runCatching { store.deleteEntry(it) } }
        }
    }

    @Synchronized
    override fun make(pcId: String): ByteArray {
        waiting[pcId]?.let { return it.second }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) throw IllegalStateException("needs Android 11")
        clear(pcId, prefs.getString(pcId, null))
        val alias = prefix(pcId) + UUID.randomUUID()
        val public = encodeLinuxUnlockPublicKey(LinuxUnlockKeys.createKey(alias).second.w)
        waiting[pcId] = alias to public
        return public
    }

    @SuppressLint("ApplySharedPref")
    @Synchronized
    override fun keep(pcId: String) {
        val (alias, _) = waiting.remove(pcId) ?: return
        // On the disk before the one from before goes.
        if (prefs.edit().putString(pcId, alias).commit()) clear(pcId, alias)
    }

    @Synchronized
    override fun drop(pcId: String) {
        if (waiting.remove(pcId) != null) clear(pcId, prefs.getString(pcId, null))
    }

    @Synchronized
    override fun forget(pcId: String) {
        waiting.remove(pcId)
        prefs.edit().remove(pcId).apply()
        clear(pcId)
    }

    /** Whether this phone was let in to answer [pcId]'s prompts. Its key may be gone since ([signer]). */
    fun has(pcId: String): Boolean = prefs.contains(pcId)

    /**
     * What signs one Yes for [pcId], once a finger let it ([FingerCheck.ask]). Null when there's no
     * key any more, as after a fingerprint was added: the owner has to turn it on again at the PC.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    fun signer(pcId: String): Signature? = runCatching {
        val alias = prefs.getString(pcId, null)?.takeIf { it.startsWith(prefix(pcId)) } ?: return null
        val key = store().getKey(alias, null) as? PrivateKey ?: return null
        Signature.getInstance("SHA256withECDSA").apply { initSign(key) }
    }.getOrNull()
}
