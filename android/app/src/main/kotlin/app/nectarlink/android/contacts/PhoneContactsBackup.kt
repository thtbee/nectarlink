// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.contacts

import android.content.Context
import android.net.Uri
import android.os.SystemClock
import android.provider.ContactsContract.Contacts
import android.util.Log
import app.nectarlink.core.BackupCard
import app.nectarlink.core.BackupContactsPage
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.security.MessageDigest

/**
 * A PC's backup of this phone's contacts (docs/protocol/backup.md, #1591): each one's vCard as
 * Android writes it to share a contact, in the order of their numbers. Only reads: nothing here
 * adds, changes or deletes a contact. Android joins what several accounts hold about a person
 * into one contact, so each is one card, with the small photo Android keeps for lists.
 */
internal object PhoneContactsBackup {
    private const val TAG = "PhoneContactsBackup"

    /** A page stops growing past this: it has to fit in a frame. */
    internal const val PAGE_BYTES = 512 * 1024

    /** One contact's vCard: at most this many bytes (docs/protocol/backup.md). */
    internal const val MAX_CARD_BYTES = 256 * 1024

    /** A page that takes longer ends where it got to, well before the PC stops waiting for it. */
    private const val PAGE_MS = 10_000L

    private val UNREADABLE = BackupContactsPage(
        readable = false, same = false, cards = emptyList(), next = null, mark = null, leftOut = 0u,
    )

    /** Up to [limit] contacts numbered past [after]; only `same` when nothing changed since the mark [seen]. */
    fun page(context: Context, after: Long, limit: Int, seen: String?): BackupContactsPage? {
        if (!PhoneContacts.canRead(context)) return UNREADABLE
        return try {
            val mark = if (after <= 0L) currentMark(context) else null
            if (mark != null && mark == seen) {
                return BackupContactsPage(readable = true, same = true, cards = emptyList(), next = null, mark = mark, leftOut = 0u)
            }
            val until = SystemClock.elapsedRealtime() + PAGE_MS
            context.contentResolver.query(
                Contacts.CONTENT_URI,
                arrayOf(Contacts._ID, Contacts.LOOKUP_KEY),
                "${Contacts._ID} > ?",
                arrayOf(after.toString()),
                "${Contacts._ID} ASC",
            )?.use { c ->
                val people = generateSequence { if (c.moveToNext()) c.getLong(0) to c.getString(1).orEmpty() else null }
                fill(people.iterator(), limit, late = { SystemClock.elapsedRealtime() >= until }) { key, photo ->
                    card(context, key, photo)
                }.copy(mark = mark)
            }
        } catch (e: SecurityException) {
            Log.w(TAG, "may not read contacts for a backup: ${e.javaClass.name}")
            UNREADABLE
        } catch (e: Exception) {
            Log.w(TAG, "can't read contacts for a backup: ${e.javaClass.name}")
            null
        }
    }

    /**
     * A page of [people] (number and lookup key): their cards as [read] gives them, without the photo
     * if that's too large, up to [limit], [PAGE_BYTES] or until [late]. At least one is looked at, so
     * every page moves on; one that can't be read is counted and passed over.
     */
    internal fun fill(
        people: Iterator<Pair<Long, String>>,
        limit: Int,
        late: () -> Boolean,
        read: (key: String, photo: Boolean) -> ByteArray?,
    ): BackupContactsPage {
        val cards = mutableListOf<BackupCard>()
        var bytes = 0
        var leftOut = 0
        var last: Long? = null
        while (people.hasNext()) {
            val looked = cards.size + leftOut
            if (looked > 0 && (looked >= limit || bytes >= PAGE_BYTES || late())) {
                return BackupContactsPage(readable = true, same = false, cards = cards, next = last, mark = null, leftOut = leftOut.toUInt())
            }
            val (id, key) = people.next()
            last = id
            val card = if (key.isEmpty()) null else read(key, true)?.takeIf(::isCard) ?: read(key, false)?.takeIf(::isCard)
            if (card == null) {
                leftOut++
            } else {
                cards += BackupCard(id = id, card = card)
                bytes += card.size
            }
        }
        return BackupContactsPage(readable = true, same = false, cards = cards, next = null, mark = null, leftOut = leftOut.toUInt())
    }

    /** Whether [bytes] are one whole vCard of a size that's backed up. */
    internal fun isCard(bytes: ByteArray): Boolean {
        if (bytes.size > MAX_CARD_BYTES) return false
        val text = String(bytes, Charsets.ISO_8859_1).trim()
        return text.startsWith("BEGIN:VCARD") && text.endsWith("END:VCARD")
    }

    /** The vCard Android writes for the contact [key]; null when it can't, or once it's too large. */
    private fun card(context: Context, key: String, photo: Boolean): ByteArray? = try {
        val uri = Uri.withAppendedPath(Contacts.CONTENT_VCARD_URI, key).let {
            if (photo) it else it.buildUpon().appendQueryParameter(Contacts.QUERY_PARAMETER_VCARD_NO_PHOTO, "true").build()
        }
        context.contentResolver.openAssetFileDescriptor(uri, "r")?.use { file ->
            file.createInputStream().use { readUpTo(it, MAX_CARD_BYTES) }
        }
    } catch (e: SecurityException) {
        throw e
    } catch (e: Exception) {
        Log.w(TAG, "can't read a contact for a backup: ${e.javaClass.name}")
        null
    }

    /** All of [input], or null when it holds more than [most] bytes. */
    internal fun readUpTo(input: InputStream, most: Int): ByteArray? {
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        while (true) {
            val n = input.read(buffer)
            if (n < 0) return out.toByteArray()
            if (out.size() + n > most) return null
            out.write(buffer, 0, n)
        }
    }

    /** Stands for every contact and when each last changed; cheap beside writing their vCards. */
    private fun currentMark(context: Context): String? =
        context.contentResolver.query(
            Contacts.CONTENT_URI,
            arrayOf(Contacts._ID, Contacts.CONTACT_LAST_UPDATED_TIMESTAMP),
            null,
            null,
            "${Contacts._ID} ASC",
        )?.use { c -> markOf(generateSequence { if (c.moveToNext()) c.getLong(0) to c.getLong(1) else null }) }

    /** [people]'s numbers and when each last changed, as one short text. */
    internal fun markOf(people: Sequence<Pair<Long, Long>>): String {
        val digest = MessageDigest.getInstance("SHA-256")
        for ((id, updated) in people) digest.update("$id:$updated\n".toByteArray())
        return digest.digest().take(16).joinToString("") { "%02x".format(it) }
    }
}
