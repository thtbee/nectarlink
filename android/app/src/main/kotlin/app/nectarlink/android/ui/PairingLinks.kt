// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.content.Context
import android.net.Uri
import androidx.core.content.edit
import java.security.MessageDigest

/** Longest name a pairing link may show. */
private const val MAX_LINK_NAME = 40

/**
 * The name [link] gives its device, fit to show: without the characters that don't
 * show or that reorder text, and cut to [MAX_LINK_NAME]. Null when it gives none.
 */
fun pairingLinkName(link: String): String? {
    val raw = runCatching { Uri.parse(link).getQueryParameter("n") }.getOrNull() ?: return null
    val clean = buildString {
        raw.codePoints().forEach { c ->
            when (Character.getType(c).toByte()) {
                Character.CONTROL, Character.FORMAT, Character.LINE_SEPARATOR, Character.PARAGRAPH_SEPARATOR,
                Character.SURROGATE, Character.PRIVATE_USE,
                -> append(' ')
                else -> appendCodePoint(c)
            }
        }
    }.replace(Regex("\\s+"), " ").trim()
    if (clean.isEmpty()) return null
    if (clean.codePointCount(0, clean.length) <= MAX_LINK_NAME) return clean
    return clean.substring(0, clean.offsetByCodePoints(0, MAX_LINK_NAME - 1)).trimEnd() + "…"
}

/** Remembers pairing links already used, so each is used at most once. */
class PairingLinks(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("pairing_links", Context.MODE_PRIVATE)

    /** True if [link] has already been consumed. */
    fun isUsed(link: String): Boolean {
        val digest = hash(link)
        val used = prefs.getString(KEY, "").orEmpty().split(',').filter { it.isNotEmpty() }
        return digest in used
    }

    /** True the first time a link is seen; false if it was used before. */
    fun consume(link: String): Boolean {
        // Store a hash: the link itself contains a (one-time) secret.
        val digest = hash(link)
        val used = prefs.getString(KEY, "").orEmpty().split(',').filter { it.isNotEmpty() }
        if (digest in used) return false
        prefs.edit { putString(KEY, (used + digest).takeLast(MAX_REMEMBERED).joinToString(",")) }
        return true
    }

    /** Lets [link] be used once more. */
    fun forget(link: String) {
        val used = prefs.getString(KEY, "").orEmpty().split(',').filter { it.isNotEmpty() }
        prefs.edit { putString(KEY, (used - hash(link)).joinToString(",")) }
    }

    private fun hash(link: String): String =
        MessageDigest.getInstance("SHA-256").digest(link.toByteArray())
            .joinToString("") { "%02x".format(it) }

    private companion object {
        const val KEY = "used"
        const val MAX_REMEMBERED = 20
    }
}
