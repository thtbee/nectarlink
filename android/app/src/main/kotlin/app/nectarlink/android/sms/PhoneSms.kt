// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.sms

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.database.Cursor
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.ContactsContract
import android.provider.Telephony
import android.telephony.PhoneNumberUtils
import android.telephony.SmsManager
import android.telephony.SubscriptionManager
import android.telephony.TelephonyManager
import android.util.Log
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.core.CallSim
import app.nectarlink.core.ReadFailure
import app.nectarlink.core.SmsAttachment
import app.nectarlink.core.SmsFound
import app.nectarlink.core.SmsMessage
import app.nectarlink.core.SmsPart
import app.nectarlink.core.SmsPartData
import app.nectarlink.core.SmsPlace
import app.nectarlink.core.SmsResults
import app.nectarlink.core.SmsThread
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.Locale
import java.util.Optional
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * The phone's text messages, for PCs (docs/protocol/sms.md): lists
 * conversations and messages (SMS and MMS), sends texts, and says when
 * anything changed. Only reads: Android lets only the default SMS app
 * change the messages store.
 */
internal class PhoneSms(context: Context, private val onChange: () -> Unit) {
    private val context = context.applicationContext
    private val resolver = context.contentResolver
    private val handler = Handler(Looper.getMainLooper())
    private var observer: ContentObserver? = null
    private val notify = Runnable { onChange() }

    /** Names and photos looked up so far, until the phone's contacts change. */
    private class Known {
        val people = ConcurrentHashMap<String, Pair<String?, String?>>()
        val photos = ConcurrentHashMap<String, Optional<ByteArray>>()
    }

    @Volatile
    private var known = Known()
    private var contactsObserver: ContentObserver? = null

    /**
     * Follows the contacts, so that one text doesn't look up every conversation's people and
     * pack their photos again. Without it nothing is kept from one list to the next.
     */
    private fun watchContacts() {
        if (contactsObserver != null || !granted(context, Manifest.permission.READ_CONTACTS)) return
        runCatching {
            contactsObserver = object : ContentObserver(handler) {
                override fun onChange(selfChange: Boolean) {
                    known = Known()
                }
            }.also { resolver.registerContentObserver(ContactsContract.AUTHORITY_URI, true, it) }
            known = Known()
        }.onFailure {
            contactsObserver = null
            Log.w(TAG, "couldn't watch contacts: ${it.javaClass.name}")
        }
    }

    fun start() {
        watchContacts()
        if (observer != null || !canRead(context)) return
        runCatching {
            observer = object : ContentObserver(handler) {
                // Sending or receiving touches several rows: say it once.
                override fun onChange(selfChange: Boolean) {
                    handler.removeCallbacks(notify)
                    handler.postDelayed(notify, SETTLE_MS)
                }
            }.also { obs ->
                // Which of these the messages store announces a change on differs
                // between Android versions and SMS apps, so watch all three.
                for (uri in WATCHED_URIS) resolver.registerContentObserver(Uri.parse(uri), true, obs)
            }
        }.onFailure {
            observer?.let { obs -> runCatching { resolver.unregisterContentObserver(obs) } }
            observer = null
            Log.w(TAG, "couldn't watch messages: ${it.javaClass.name}")
        }
    }

    fun stop() {
        observer?.let { obs -> runCatching { resolver.unregisterContentObserver(obs) } }
        observer = null
        contactsObserver?.let { obs -> runCatching { resolver.unregisterContentObserver(obs) } }
        contactsObserver = null
        known = Known()
        handler.removeCallbacks(notify)
    }

    // ---- Conversations ----

    fun threads(limit: Int): List<SmsThread> = threadsWhere(limit)

    /** The conversations after [before], the last one of a list. */
    fun threadsBefore(before: SmsPlace, limit: Int): List<SmsThread> {
        val last = before.id.toLongOrNull() ?: 0
        return threadsWhere(limit, "${Telephony.Threads.DATE} <= ?", arrayOf(before.date.toString())) { id, date ->
            date < before.date || id < last
        }
    }

    /** The conversations with exactly [people], whichever way their numbers are written. */
    fun threadsWith(people: List<String>): List<SmsThread> = reading {
        val wanted = SmsAddress.people(people)
        if (wanted.isEmpty()) return@reading emptyList()
        val addresses = canonicalAddresses()
        val ids = resolver.query(
            Uri.parse("content://mms-sms/conversations?simple=true"),
            arrayOf(Telephony.Threads._ID, Telephony.Threads.RECIPIENT_IDS),
            null,
            null,
            null,
        )?.use { c ->
            buildList<Long> {
                while (c.moveToNext()) {
                    val with = SmsAddress.people(c.getString(1).orEmpty().split(' ').map { it.toLongOrNull()?.let(addresses::get) })
                    if (with.size == wanted.size && with.all { a -> wanted.any { SmsAddress.samePerson(a, it) } }) add(c.getLong(0))
                }
            }
        } ?: throw ReadFailure.Failed("no answer")
        threadsOf(ids)
    }

    /** The conversations with these numbers, those that are still there. */
    private fun threadsOf(ids: List<Long>): List<SmsThread> = ids.chunked(MAX_IDS).flatMap { some ->
        threadsWhere(some.size, "${Telephony.Threads._ID} IN (${some.joinToString(",")})")
    }

    /** Up to [limit] conversations that [selection] and [wanted] (a number and a date) let through, newest first. */
    private fun threadsWhere(
        limit: Int,
        selection: String? = null,
        args: Array<String>? = null,
        wanted: (Long, Long) -> Boolean = { _, _ -> true },
    ): List<SmsThread> = reading {
        val addresses = canonicalAddresses()
        val contacts = Contacts()
        val uri = Uri.parse("content://mms-sms/conversations?simple=true")
        val columns = arrayOf(
            Telephony.Threads._ID,
            Telephony.Threads.DATE,
            Telephony.Threads.RECIPIENT_IDS,
            Telephony.Threads.SNIPPET,
            Telephony.Threads.READ,
            Telephony.Threads.HAS_ATTACHMENT,
            Telephony.Threads.MESSAGE_COUNT,
        )
        // A phone whose provider doesn't know the count still lists every conversation.
        val cursor = runCatching { resolver.query(uri, columns, selection, args, "${Telephony.Threads.DATE} DESC") }
            .getOrElse { resolver.query(uri, columns.dropLast(1).toTypedArray(), selection, args, "${Telephony.Threads.DATE} DESC") }
        (cursor ?: throw ReadFailure.Failed("no answer")).use { c ->
            val counted = c.columnCount == columns.size
            buildList {
                for (at in inOrder(c)) {
                    if (size >= limit) break
                    c.moveToPosition(at)
                    if (!wanted(c.getLong(0), c.getLong(1))) continue
                    // Conversations left with no SMS or MMS (emptied, or RCS
                    // only, which Android keeps in the messaging app) aren't listed.
                    if (counted && !c.isNull(6) && c.getInt(6) == 0) continue
                    val id = c.getLong(0)
                    val listed = c.getString(2).orEmpty().split(' ').mapNotNull { it.toLongOrNull()?.let(addresses::get) }
                    // A conversation whose people the store's address list lacks still has
                    // messages that say who they're with (#1198).
                    val people = SmsAddress.people(listed).ifEmpty { peopleFromMessages(id) }
                    if (people.isEmpty()) continue
                    val names = people.map { contacts.name(it).orEmpty() }
                    val snippet = c.getString(3)?.takeIf { it.isNotBlank() }
                        ?: if (c.getInt(5) != 0) PICTURE_SNIPPET else ""
                    add(
                        SmsThread(
                            id = id.toString(),
                            addresses = people,
                            names = names,
                            snippet = snippet,
                            date = c.getLong(1),
                            unread = if (c.getInt(4) == 0) unreadIn(id) else 0u,
                            fresh = if (c.getInt(4) == 0) unreadIn(id, unseenOnly = true) else 0u,
                            photo = people.singleOrNull()?.let(contacts::photo),
                        ),
                    )
                }
            }
        }
    }

    /**
     * The places of the conversations in [c] (a number, then a date, the latest date first), of one
     * date from the higher number down: the store doesn't say in which order it gives those, and the
     * next page goes on after the last one.
     */
    private fun inOrder(c: Cursor): Sequence<Int> = sequence {
        var at = 0
        while (c.moveToPosition(at)) {
            val date = c.getLong(1)
            val same = mutableListOf(c.getLong(0) to at)
            at++
            while (c.moveToPosition(at) && c.getLong(1) == date) same += c.getLong(0) to at++
            same.sortByDescending { it.first }
            for ((_, place) in same) yield(place)
        }
    }

    // ---- Looking for a text ----

    /** The messages with [text] in them after [before], newest first, and the conversations they're in. */
    fun search(text: String, before: SmsPlace?, limit: Int): SmsResults = reading {
        val found = (textsWith(text, before, limit) + pictureMessagesWith(text, before, limit))
            .sortedWith(newestFirst)
            .take(limit)
        SmsResults(found, threadsOf(found.mapNotNull { it.thread.toLongOrNull() }.distinct()))
    }

    private fun textsWith(text: String, before: SmsPlace?, limit: Int): List<SmsFound> {
        val patterns = likePatterns(text)
        val until = before?.let { " AND ${Telephony.Sms.DATE} <= ?" }.orEmpty()
        val cursor = resolver.query(
            Telephony.Sms.CONTENT_URI,
            arrayOf(Telephony.Sms._ID, Telephony.Sms.THREAD_ID, Telephony.Sms.BODY, Telephony.Sms.DATE, Telephony.Sms.TYPE),
            hasOne(Telephony.Sms.BODY, patterns) + until,
            (patterns + listOfNotNull(before?.date?.toString())).toTypedArray(),
            "${Telephony.Sms.DATE} DESC, ${Telephony.Sms._ID} DESC",
        )
        return (cursor ?: throw ReadFailure.Failed("no answer")).use { c ->
            buildList {
                while (size < limit && c.moveToNext()) {
                    if (!follows(before, c.getLong(3), mms = false, id = c.getLong(0))) continue
                    add(
                        SmsFound(
                            thread = c.getLong(1).toString(),
                            message = "sms:${c.getLong(0)}",
                            date = c.getLong(3),
                            outgoing = c.getInt(4) != Telephony.Sms.MESSAGE_TYPE_INBOX,
                            text = c.getString(2).orEmpty(),
                        ),
                    )
                }
            }
        }
    }

    /** Picture messages, and every text in a group: their words are in parts of their own. */
    private fun pictureMessagesWith(text: String, before: SmsPlace?, limit: Int): List<SmsFound> {
        // Their dates are in seconds.
        val until = before?.let { " AND ${Telephony.Mms.DATE} <= ${Math.floorDiv(it.date, 1000L)}" }.orEmpty()
        return mmsWith(text).chunked(MAX_IDS).flatMap { some ->
            resolver.query(
                Telephony.Mms.CONTENT_URI,
                arrayOf(Telephony.Mms._ID, Telephony.Mms.THREAD_ID, Telephony.Mms.DATE, Telephony.Mms.MESSAGE_BOX),
                "${Telephony.Mms._ID} IN (${some.joinToString(",")})$until",
                null,
                "${Telephony.Mms.DATE} DESC",
            )?.use { c ->
                buildList {
                    while (c.moveToNext()) {
                        val date = c.getLong(2) * 1000
                        if (!follows(before, date, mms = true, id = c.getLong(0))) continue
                        add(
                            SmsFound(
                                thread = c.getLong(1).toString(),
                                message = "mms:${c.getLong(0)}",
                                date = date,
                                outgoing = c.getInt(3) != Telephony.Mms.MESSAGE_BOX_INBOX,
                                text = "",
                            ),
                        )
                    }
                }
            }.orEmpty()
        }.sortedWith(newestFirst).take(limit).map { it.copy(text = mmsParts(it.message.removePrefix("mms:").toLong()).first) }
    }

    /** The numbers of the picture messages with [text] in a text part. */
    private fun mmsWith(text: String): List<Long> {
        val parts = Uri.parse("content://mms/part")
        val patterns = likePatterns(text)
        val found = mutableSetOf<Long>()
        resolver.query(parts, arrayOf("mid"), "ct LIKE 'text/plain%' AND ${hasOne("text", patterns)}", patterns.toTypedArray(), null)
            ?.use { c -> while (c.moveToNext()) found += c.getLong(0) }
        // Some phones keep a long one in a file (#1198): the newest of those are read.
        val inFiles = resolver.query(
            parts,
            arrayOf("_id", "mid", "chset"),
            "ct LIKE 'text/plain%' AND (text IS NULL OR text = '')",
            null,
            "_id DESC",
        )?.use { c ->
            buildList {
                while (size < MAX_TEXT_FILES && c.moveToNext()) {
                    add(Triple(c.getLong(0), c.getLong(1), if (c.isNull(2)) null else c.getInt(2)))
                }
            }
        }.orEmpty()
        for ((part, message, charset) in inFiles) {
            if (message !in found && partText(part, charset)?.contains(text, ignoreCase = true) == true) found += message
        }
        return found.toList()
    }

    /**
     * The latest text or picture message received in a conversation: whether it is a picture
     * message, and its number; null when it has none.
     */
    fun latestReceived(thread: Long): Pair<Boolean, Long>? = guarded(null) {
        val text = resolver.query(
            Telephony.Sms.CONTENT_URI,
            arrayOf(Telephony.Sms._ID, Telephony.Sms.DATE),
            "${Telephony.Sms.THREAD_ID} = ? AND ${Telephony.Sms.TYPE} = ?",
            arrayOf(thread.toString(), Telephony.Sms.MESSAGE_TYPE_INBOX.toString()),
            "${Telephony.Sms.DATE} DESC",
        )?.use { c -> if (c.moveToFirst()) c.getLong(0) to c.getLong(1) else null }
        val picture = resolver.query(
            Telephony.Mms.CONTENT_URI,
            arrayOf(Telephony.Mms._ID, Telephony.Mms.DATE),
            "${Telephony.Mms.THREAD_ID} = ? AND ${Telephony.Mms.MESSAGE_BOX} = ?",
            arrayOf(thread.toString(), Telephony.Mms.MESSAGE_BOX_INBOX.toString()),
            "${Telephony.Mms.DATE} DESC",
        )?.use { c -> if (c.moveToFirst()) c.getLong(0) to c.getLong(1) * 1000 else null }
        when {
            text == null && picture == null -> null
            picture == null || text != null && text.second >= picture.second -> false to text!!.first
            else -> true to picture.first
        }
    }

    /** The names and numbers of the people in a conversation, to find its notification. */
    fun peopleOf(thread: Long): List<String> = guarded(emptyList()) {
        val recipients = resolver.query(
            Uri.parse("content://mms-sms/conversations?simple=true"),
            arrayOf(Telephony.Threads.RECIPIENT_IDS),
            "${Telephony.Threads._ID} = ?",
            arrayOf(thread.toString()),
            null,
        )?.use { c -> if (c.moveToFirst()) c.getString(0) else null }.orEmpty()
        val addresses = canonicalAddresses()
        val listed = recipients.split(' ').mapNotNull { it.toLongOrNull()?.let(addresses::get) }
        val people = SmsAddress.people(listed).ifEmpty { peopleFromMessages(thread) }
        val contacts = Contacts()
        people.mapNotNull { contacts.name(it)?.takeIf(String::isNotBlank) } + people
    }

    /**
     * The messages of a conversation not read yet; with [unseenOnly], only the new ones the phone
     * hasn't shown as seen (the ones its messaging app has a notification for). The others, left
     * unread or marked so, are only unread.
     */
    private fun unreadIn(thread: Long, unseenOnly: Boolean = false): UInt =
        unreadTexts(thread, unseenOnly) + unreadPictureMessages(thread, unseenOnly)

    /** Picture messages, and every text in a group. */
    internal fun unreadPictureMessages(thread: Long, unseenOnly: Boolean): UInt =
        resolver.query(
            Telephony.Mms.CONTENT_URI,
            arrayOf(Telephony.Mms._ID),
            "${Telephony.Mms.THREAD_ID} = ? AND ${Telephony.Mms.MESSAGE_BOX} = ?" +
                // Not the reports about messages sent, which the store keeps with them.
                " AND ${Telephony.Mms.MESSAGE_TYPE} IN ($MMS_TO_DOWNLOAD, $MMS_RECEIVED)" +
                " AND ${Telephony.Mms.READ} = 0" + if (unseenOnly) " AND ${Telephony.Mms.SEEN} = 0" else "",
            arrayOf(thread.toString(), Telephony.Mms.MESSAGE_BOX_INBOX.toString()),
            null,
        )?.use { it.count.toUInt() } ?: 0u

    private fun unreadTexts(thread: Long, unseenOnly: Boolean): UInt =
        resolver.query(
            Telephony.Sms.CONTENT_URI,
            arrayOf(Telephony.Sms._ID),
            "${Telephony.Sms.THREAD_ID} = ? AND ${Telephony.Sms.READ} = 0" +
                if (unseenOnly) " AND ${Telephony.Sms.SEEN} = 0" else "",
            arrayOf(thread.toString()),
            null,
        )?.use { it.count.toUInt() } ?: 0u

    /**
     * A conversation's people from its messages, for one whose recipients aren't in the
     * store's address list: the numbers its latest texts came from or went to, else its
     * latest picture message's.
     */
    private fun peopleFromMessages(thread: Long): List<String> {
        val texts = resolver.query(
            Telephony.Sms.CONTENT_URI,
            arrayOf(Telephony.Sms.ADDRESS),
            "${Telephony.Sms.THREAD_ID} = ?",
            arrayOf(thread.toString()),
            "${Telephony.Sms.DATE} DESC",
        )?.use { c -> buildList { while (size < PEOPLE_FROM_TEXTS && c.moveToNext()) add(c.getString(0)) } }.orEmpty()
        SmsAddress.people(texts).takeIf { it.isNotEmpty() }?.let { return it }
        val latest = resolver.query(
            Telephony.Mms.CONTENT_URI,
            arrayOf(Telephony.Mms._ID, Telephony.Mms.MESSAGE_BOX),
            "${Telephony.Mms.THREAD_ID} = ?",
            arrayOf(thread.toString()),
            "${Telephony.Mms.DATE} DESC",
        )?.use { c -> if (c.moveToFirst()) c.getLong(0) to (c.getInt(1) != Telephony.Mms.MESSAGE_BOX_INBOX) else null }
            ?: return emptyList()
        return SmsAddress.people(listOf(mmsAddress(latest.first, latest.second)))
    }

    /** Recipient IDs (as conversations list them) to numbers. */
    private fun canonicalAddresses(): Map<Long, String> =
        resolver.query(Uri.parse("content://mms-sms/canonical-addresses"), arrayOf("_id", "address"), null, null, null)?.use { c ->
            buildMap { while (c.moveToNext()) c.getString(1)?.let { put(c.getLong(0), it) } }
        }.orEmpty()

    // ---- Messages ----

    fun messages(thread: String, before: Long?, limit: Int): List<SmsMessage> = reading {
        val threadId = thread.toLongOrNull() ?: return@reading emptyList()
        (sms(threadId, before, limit) + mms(threadId, before, limit))
            .sortedByDescending { it.date }
            .take(limit)
    }

    private fun sms(thread: Long, before: Long?, limit: Int): List<SmsMessage> {
        val columns = arrayOf(
            Telephony.Sms._ID, Telephony.Sms.ADDRESS, Telephony.Sms.BODY, Telephony.Sms.DATE, Telephony.Sms.TYPE,
            Telephony.Sms.SUBSCRIPTION_ID,
        )
        val (selection, args) = page(Telephony.Sms.THREAD_ID, Telephony.Sms.DATE, thread, before)
        val found = queryWithSim(Telephony.Sms.CONTENT_URI, columns, selection, args, "${Telephony.Sms.DATE} DESC")
        // No answer isn't "no texts": a PC would empty the conversation it shows.
        return (found ?: throw ReadFailure.Failed("no answer")).use { c ->
            buildList {
                while (size < limit && c.moveToNext()) {
                    val type = c.getInt(4)
                    add(
                        SmsMessage(
                            id = "sms:${c.getLong(0)}",
                            thread = thread.toString(),
                            address = SmsAddress.clean(c.getString(1)),
                            body = c.getString(2).orEmpty(),
                            date = c.getLong(3),
                            outgoing = type != Telephony.Sms.MESSAGE_TYPE_INBOX,
                            status = sentStatus(type),
                            parts = emptyList(),
                            sim = simAt(c, 5),
                        ),
                    )
                }
            }
        }
    }

    /**
     * [columns] with the SIM column last; some phones' message stores don't
     * have it, and then it's asked for without.
     */
    private fun queryWithSim(uri: Uri, columns: Array<String>, selection: String, args: Array<String>, order: String): Cursor? =
        runCatching { resolver.query(uri, columns, selection, args, order) }
            .getOrElse { resolver.query(uri, columns.dropLast(1).toTypedArray(), selection, args, order) }

    /** The SIM a message came in on or went out from, when the store says. */
    private fun simAt(c: Cursor, column: Int): String? =
        if (column < c.columnCount && !c.isNull(column)) c.getInt(column).takeIf { it >= 0 }?.toString() else null

    private fun sentStatus(type: Int): String? = when (type) {
        Telephony.Sms.MESSAGE_TYPE_SENT -> "sent"
        Telephony.Sms.MESSAGE_TYPE_OUTBOX, Telephony.Sms.MESSAGE_TYPE_QUEUED -> "pending"
        Telephony.Sms.MESSAGE_TYPE_FAILED -> "failed"
        else -> null
    }

    private fun mms(thread: Long, before: Long?, limit: Int): List<SmsMessage> {
        val columns = arrayOf(Telephony.Mms._ID, Telephony.Mms.DATE, Telephony.Mms.MESSAGE_BOX, Telephony.Mms.SUBSCRIPTION_ID)
        // MMS dates are in seconds.
        val (selection, args) = page(Telephony.Mms.THREAD_ID, Telephony.Mms.DATE, thread, before?.let { mmsCutoffSeconds(it) })
        return queryWithSim(Telephony.Mms.CONTENT_URI, columns, selection, args, "${Telephony.Mms.DATE} DESC")?.use { c ->
            buildList {
                while (size < limit && c.moveToNext()) {
                    val id = c.getLong(0)
                    val box = c.getInt(2)
                    val outgoing = box != Telephony.Mms.MESSAGE_BOX_INBOX
                    val (body, parts) = mmsParts(id)
                    add(
                        SmsMessage(
                            id = "mms:$id",
                            thread = thread.toString(),
                            address = mmsAddress(id, outgoing),
                            body = body,
                            date = c.getLong(1) * 1000,
                            outgoing = outgoing,
                            status = when (box) {
                                Telephony.Mms.MESSAGE_BOX_SENT -> "sent"
                                Telephony.Mms.MESSAGE_BOX_OUTBOX -> "pending"
                                Telephony.Mms.MESSAGE_BOX_FAILED -> "failed"
                                else -> null
                            },
                            parts = parts,
                            sim = simAt(c, 3),
                        ),
                    )
                }
            }
        }.orEmpty()
    }

    /** Selection for a thread's messages, before a date when paging back. */
    private fun page(threadColumn: String, dateColumn: String, thread: Long, before: Long?): Pair<String, Array<String>> =
        if (before == null) {
            "$threadColumn = ?" to arrayOf(thread.toString())
        } else {
            "$threadColumn = ? AND $dateColumn < ?" to arrayOf(thread.toString(), before.toString())
        }

    /** An MMS's text, and its pictures (and other attachments). */
    private fun mmsParts(message: Long): Pair<String, List<SmsPart>> {
        val text = StringBuilder()
        val parts = mutableListOf<SmsPart>()
        resolver.query(
            Uri.parse("content://mms/part"),
            arrayOf("_id", "ct", "text", "chset"),
            "mid = ?",
            arrayOf(message.toString()),
            null,
        )?.use { c ->
            while (c.moveToNext()) {
                val mime = c.getString(1).orEmpty()
                when {
                    SmsAddress.isText(mime) -> {
                        // A long text can be kept in the part's file instead of its column (#1198).
                        val part = c.getString(2)?.takeIf { it.isNotEmpty() }
                            ?: partText(c.getLong(0), if (c.isNull(3)) null else c.getInt(3))
                        part?.takeIf { it.isNotEmpty() }?.let { if (text.isNotEmpty()) text.append('\n'); text.append(it) }
                    }
                    SmsAddress.isLayout(mime) -> {}
                    else -> parts += SmsPart(id = "mms-part:${c.getLong(0)}", mime = mime, size = 0u)
                }
            }
        }
        return text.toString() to parts
    }

    /** An MMS text part kept in its file, in its character set ([mib]); null when it can't be read. */
    private fun partText(part: Long, mib: Int?): String? = runCatching {
        resolver.openInputStream(Uri.parse("content://mms/part/$part"))?.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8 * 1024)
            while (out.size() < MAX_TEXT_PART_BYTES) {
                val n = input.read(buffer, 0, minOf(buffer.size, MAX_TEXT_PART_BYTES - out.size()))
                if (n < 0) break
                out.write(buffer, 0, n)
            }
            String(out.toByteArray(), SmsAddress.charsetOf(mib))
        }
    }.getOrNull()

    /** Who sent an MMS (received), or its first recipient (sent). */
    private fun mmsAddress(message: Long, outgoing: Boolean): String {
        val type = if (outgoing) PDU_TO else PDU_FROM
        return resolver.query(
            Uri.parse("content://mms/$message/addr"),
            arrayOf("address"),
            "type = ?",
            arrayOf(type.toString()),
            null,
        )?.use { c ->
            // The first real address: a sent message's own can be a stand-in for nobody.
            var found = ""
            while (found.isEmpty() && c.moveToNext()) found = SmsAddress.clean(c.getString(0))
            found
        }.orEmpty()
    }

    fun part(id: String): SmsPartData? = guarded(null) {
        val partId = id.removePrefix("mms-part:").takeIf { id.startsWith("mms-part:") }?.toLongOrNull() ?: return@guarded null
        val uri = Uri.parse("content://mms/part/$partId")
        val mime = resolver.query(uri, arrayOf("ct"), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
            ?: return@guarded null
        val data = resolver.openInputStream(uri)?.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                out.write(buffer, 0, n)
                if (out.size() > MAX_PART_BYTES) return@guarded null
            }
            out.toByteArray()
        } ?: return@guarded null
        SmsPartData(mime, data)
    }

    // ---- Sending ----

    /**
     * Sends a text or MMS to each recipient, on the SIM [sim] (an id from
     * [sims]) or the phone's default; Android keeps it in Sent, in the
     * conversation with that number however it was written here.
     */
    fun send(to: List<String>, body: String, attachments: List<SmsAttachment> = emptyList(), sim: String? = null): Boolean =
        send(context, to, body, attachments, sim)

    /**
     * One group text to everyone in [to] (#720): an MMS addressed to them all,
     * so their replies go to the group, on the SIM [sim] or the default.
     */
    fun sendGroup(to: List<String>, body: String, attachments: List<SmsAttachment> = emptyList(), sim: String? = null): Boolean =
        sendGroup(context, to, body, attachments, sim)

    /**
     * The SIMs this phone texts from (#474), as "SIM 1 · Orange", and the one
     * it uses without asking. Empty without Phone access.
     */
    @SuppressLint("MissingPermission")
    fun sims(): List<CallSim> {
        if (!canListSims(context)) return emptyList()
        return runCatching {
            val subscriptions = context.getSystemService(SubscriptionManager::class.java) ?: return emptyList()
            val default = SubscriptionManager.getDefaultSmsSubscriptionId()
            subscriptions.activeSubscriptionInfoList.orEmpty().sortedBy { it.simSlotIndex }.map { info ->
                val label = PhoneCalls.simLabelOf(
                    info.simSlotIndex.takeIf { it >= 0 }?.plus(1),
                    info.displayName?.toString(),
                    info.carrierName?.toString(),
                    info.subscriptionId.toString(),
                ).take(MAX_SIM_LABEL)
                CallSim(id = info.subscriptionId.toString(), label = label, isDefault = info.subscriptionId == default)
            }
        }.getOrElse {
            Log.w(TAG, "can't list the SIMs: ${it.javaClass.name}")
            emptyList()
        }
    }

    /** For lists a PC asks for: one that can't be read is an error, as an empty one says there's nothing. */
    private inline fun <T> reading(block: () -> T): T = try {
        block()
    } catch (e: Exception) {
        Log.w(TAG, "can't read messages: ${e.javaClass.name}")
        throw e as? ReadFailure ?: ReadFailure.Failed(e.javaClass.name)
    }

    private inline fun <T> guarded(fallback: T, block: () -> T): T = try {
        block()
    } catch (e: Exception) {
        Log.w(TAG, "can't read or send messages: ${e.javaClass.name}")
        fallback
    }

    /**
     * Contact names and photos, looked up once per address: a number in each way it can be
     * written (as stored, international, national, #1198), work-profile contacts too where
     * the phone lets them show, and email addresses by email.
     */
    private inner class Contacts {
        private val allowed = granted(context, Manifest.permission.READ_CONTACTS)
        /** What's looked up goes where it was asked for, also when the contacts change meanwhile. */
        private val kept = if (contactsObserver != null) known else Known()
        private val country by lazy { countryIso(context) }

        private fun lookup(address: String): Pair<String?, String?> = kept.people.getOrPut(address) {
            if (!allowed) return null to null
            val kind = SmsAddress.kind(address)
            if (kind == SmsAddress.Kind.EMAIL) return@getOrPut emailLookup(address) ?: (null to null)
            val e164 = if (kind == SmsAddress.Kind.NUMBER) {
                runCatching { PhoneNumberUtils.formatNumberToE164(address, country) }.getOrNull()
            } else {
                null
            }
            val national = e164?.let { runCatching { PhoneNumberUtils.formatNumber(it, country) }.getOrNull() }
            SmsAddress.lookupForms(address, e164, national).firstNotNullOfOrNull(::phoneLookup) ?: (null to null)
        }

        /** The contact with [number], work profile included where allowed; null when none. */
        private fun phoneLookup(number: String): Pair<String?, String?>? = query(
            listOf(ContactsContract.PhoneLookup.ENTERPRISE_CONTENT_FILTER_URI, ContactsContract.PhoneLookup.CONTENT_FILTER_URI),
            number,
            arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME, ContactsContract.PhoneLookup.PHOTO_THUMBNAIL_URI),
        )

        /** The contact with this email address; null when none. */
        private fun emailLookup(email: String): Pair<String?, String?>? = query(
            listOf(
                ContactsContract.CommonDataKinds.Email.ENTERPRISE_CONTENT_LOOKUP_URI,
                ContactsContract.CommonDataKinds.Email.CONTENT_LOOKUP_URI,
            ),
            email,
            arrayOf(ContactsContract.Data.DISPLAY_NAME, ContactsContract.Data.PHOTO_THUMBNAIL_URI),
        )

        /**
         * Name and photo of the first contact under the first of [bases] that answers for
         * [key]; the next base only when one fails (a phone without the work-profile one).
         */
        private fun query(bases: List<Uri>, key: String, columns: Array<String>): Pair<String?, String?>? {
            for (base in bases) {
                val answer = runCatching {
                    resolver.query(Uri.withAppendedPath(base, Uri.encode(key)), columns, null, null, null)
                        ?.use { c: Cursor -> if (c.moveToFirst()) c.getString(0) to c.getString(1) else null }
                }
                if (answer.isSuccess) return answer.getOrNull()?.takeIf { !it.first.isNullOrBlank() }
            }
            return null
        }

        fun name(number: String): String? = lookup(number).first

        fun photo(number: String): ByteArray? =
            kept.photos.getOrPut(number) { Optional.ofNullable(readPhoto(number)) }.orElse(null)

        private fun readPhoto(number: String): ByteArray? {
            val uri = lookup(number).second?.let(Uri::parse) ?: return null
            return runCatching {
                val bitmap = resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it) } ?: return null
                try {
                    generateSequence(85) { it - 15 }.takeWhile { it >= 40 }
                        .map { q -> ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, q, it) }.toByteArray() }
                        .firstOrNull { it.size <= MAX_PHOTO_BYTES }
                } finally {
                    bitmap.recycle()
                }
            }.getOrNull()
        }
    }

    companion object {
        /** Numbers named in one question to the store. */
        private const val MAX_IDS = 500
        /** Most text parts of picture messages read from their files for one search. */
        private const val MAX_TEXT_FILES = 200

        /** As a PC pages: the latest first; of one date, picture messages before texts, then the higher number. */
        private val newestFirst = compareByDescending<SmsFound> { it.date }
            .thenByDescending { it.message.startsWith("mms:") }
            .thenByDescending { it.message.substring(4).toLong() }

        /** Whether the message [id] of [date] comes after [before] in that order. */
        internal fun follows(before: SmsPlace?, date: Long, mms: Boolean, id: Long): Boolean {
            if (before == null || date < before.date) return true
            if (date > before.date) return false
            val (lastIsMms, last) = parseMessageId(before.id) ?: return false
            return if (mms == lastIsMms) id < last else lastIsMms
        }

        /**
         * What finds [text] with SQL's LIKE, where % and _ stand for other letters unless they're
         * escaped ([hasOne]). LIKE takes an English capital for its small letter and no other, so
         * those are looked for in each way they're usually written.
         */
        internal fun likePatterns(text: String): List<String> {
            val written = if (text.all { it.code < 128 }) {
                listOf(text)
            } else {
                val small = text.lowercase()
                listOf(text, small, text.uppercase(), small.replaceFirstChar { it.titlecase() }).distinct()
            }
            return written.map { "%" + it.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%" }
        }

        /** The condition that [column] is like one of [patterns]. */
        private fun hasOne(column: String, patterns: List<String>): String =
            patterns.joinToString(" OR ", "(", ")") { "$column LIKE ? ESCAPE '\\'" }

        /** The MMS seconds cutoff for a protocol milliseconds cutoff: an MMS inside the cutoff's second counts as older. */
        internal fun mmsCutoffSeconds(beforeMs: Long): Long =
            Math.floorDiv(beforeMs, 1000L) + if (Math.floorMod(beforeMs, 1000L) == 0L) 0 else 1

        private const val TAG = "PhoneSms"
        private const val SETTLE_MS = 1000L
        private val WATCHED_URIS = listOf("content://mms-sms/", "content://sms", "content://mms")
        /** Latest texts looked through for a conversation's people when the address list lacks them. */
        private const val PEOPLE_FROM_TEXTS = 20
        /** Most of an MMS text part read from its file. */
        private const val MAX_TEXT_PART_BYTES = 64 * 1024
        private const val MAX_PART_BYTES = 900 * 1024
        private const val MAX_PHOTO_BYTES = 16 * 1024
        private const val MMS_CACHE_DIR = "mms"
        private const val MMS_CACHE_TTL_MS = 5 * 60 * 1000L
        private const val RECENT_SMS_WINDOW_MS = 60_000L
        /** Picture messages of the last minute looked through for a notification's text. */
        private const val RECENT_MMS = 10
        /** What a conversation whose latest message is a picture says. */
        private const val PICTURE_SNIPPET = "Picture"
        // MMS address types (PduHeaders.FROM and TO).
        private const val PDU_FROM = 137
        private const val PDU_TO = 151
        // MMS message types (PduHeaders.MESSAGE_TYPE_NOTIFICATION_IND and MESSAGE_TYPE_RETRIEVE_CONF).
        private const val MMS_TO_DOWNLOAD = 130
        private const val MMS_RECEIVED = 132
        private const val MAX_SIM_LABEL = 64

        private val required = arrayOf(
            Manifest.permission.READ_SMS,
            Manifest.permission.SEND_SMS,
        )
        val permissions get() = required.copyOf()

        private fun granted(context: Context, permission: String) =
            ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED

        fun canRead(context: Context) = granted(context, Manifest.permission.READ_SMS)

        /**
         * The country numbers are written for here, as an ISO code ("US"): the SIM's, else
         * the network's, else the phone's language region. Needs no permission. [subId] for one of
         * two SIMs, which can be from different countries; null for the phone's own.
         */
        private fun countryIso(context: Context, subId: Int? = null): String {
            val telephony = runCatching {
                val phone = context.getSystemService(TelephonyManager::class.java)
                if (subId == null) phone else phone?.createForSubscriptionId(subId)
            }.getOrNull()
            val iso = runCatching { telephony?.simCountryIso }.getOrNull()?.takeIf { it.isNotBlank() }
                ?: runCatching { telephony?.networkCountryIso }.getOrNull()?.takeIf { it.isNotBlank() }
                ?: Locale.getDefault().country
            return iso.uppercase(Locale.ROOT)
        }

        /**
         * A message's id as the PC has it (`sms:12` for a text, `mms:7` for a picture message): whether
         * it is a picture message, and its number; null for anything else, so nothing but numbers
         * goes on to the helper.
         */
        internal fun parseMessageId(id: String): Pair<Boolean, Long>? {
            val mms = when {
                id.startsWith("sms:") -> false
                id.startsWith("mms:") -> true
                else -> return null
            }
            val digits = id.substring(4)
            if (digits.length !in 1..18 || !digits.all { it in '0'..'9' }) return null
            return digits.toLongOrNull()?.takeIf { it > 0 }?.let { mms to it }
        }

        fun canSend(context: Context) = granted(context, Manifest.permission.SEND_SMS)

        /** Whether a group text (one MMS to several numbers, #720) can go out: texting, on a phone with messaging. */
        fun canSendGroup(context: Context) =
            canSend(context) && context.packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY_MESSAGING)

        /** Whether the SIMs can be listed to pick one for a text (Phone access). */
        fun canListSims(context: Context) =
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY) &&
                granted(context, Manifest.permission.READ_PHONE_STATE)

        /** The SIM a text sent with [sim] goes out on: that one, else the one for texts; null when unknown. */
        private fun sendingSim(sim: String?): Int? = sim?.toIntOrNull()?.takeIf { it >= 0 }
            ?: runCatching { SmsManager.getDefaultSmsSubscriptionId() }.getOrNull()?.takeIf { it >= 0 }

        /**
         * Whether SIM [sim] is no longer in the phone, or off: Android drops a text sent on it
         * without a word. False when the SIMs can't be read, or aren't yet after a restart.
         */
        @SuppressLint("MissingPermission")
        private fun simGone(context: Context, sim: String?): Boolean {
            if (sim == null || !canListSims(context)) return false
            val active = runCatching {
                context.getSystemService(SubscriptionManager::class.java)
                    ?.activeSubscriptionInfoList.orEmpty().map { it.subscriptionId }
            }.getOrDefault(emptyList())
            return isGone(sim, active).also { if (it) Log.w(TAG, "the SIM to text on isn't in the phone") }
        }

        /** Whether [sim] is a SIM's ID that isn't among the [active] ones; never when there are none. */
        internal fun isGone(sim: String, active: List<Int>): Boolean {
            val id = sim.toIntOrNull()?.takeIf { it >= 0 } ?: return false
            return active.isNotEmpty() && id !in active
        }

        /** The SmsManager for SIM [sim] (a subscription ID), or the default one. */
        private fun managerFor(context: Context, sim: String?): SmsManager {
            val default = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                context.getSystemService(SmsManager::class.java)
            } else {
                @Suppress("DEPRECATION")
                SmsManager.getDefault()
            }
            val subId = sim?.toIntOrNull()?.takeIf { it >= 0 } ?: return default
            return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                default.createForSubscriptionId(subId)
            } else {
                @Suppress("DEPRECATION")
                SmsManager.getSmsManagerForSubscriptionId(subId)
            }
        }

        fun hasAll(context: Context) = required.all { granted(context, it) }

        /**
         * Checks whether `Telephony.Sms` already contains a message with `body`
         * within 60 seconds of `aroundTimeMs` (so notifications from the default
         * SMS app aren't duplicated as `NotificationConversation`s when the SMS
         * provider already supplies them).
         */
        fun isRecentSmsInProvider(context: Context, body: String, aroundTimeMs: Long): Boolean {
            if (!canRead(context)) return false
            val trimmed = body.trim()
            if (trimmed.isEmpty()) return false
            val now = System.currentTimeMillis()
            val minDate = minOf(aroundTimeMs, now) - RECENT_SMS_WINDOW_MS
            val maxDate = maxOf(aroundTimeMs, now) + RECENT_SMS_WINDOW_MS
            return isRecentMms(context, trimmed, minDate, maxDate) || runCatching {
                context.contentResolver.query(
                    Telephony.Sms.CONTENT_URI,
                    arrayOf(Telephony.Sms.BODY),
                    "${Telephony.Sms.DATE} >= ? AND ${Telephony.Sms.DATE} <= ?",
                    arrayOf(minDate.toString(), maxDate.toString()),
                    "${Telephony.Sms.DATE} DESC",
                )?.use { c ->
                    while (c.moveToNext()) {
                        if (c.getString(0)?.trim() == trimmed) return@use true
                    }
                    false
                } ?: false
            }.getOrDefault(false)
        }

        /** The same among picture messages, which every text in a group is. */
        internal fun isRecentMms(context: Context, text: String, minDate: Long, maxDate: Long): Boolean = runCatching {
            val resolver = context.contentResolver
            val ids = resolver.query(
                Telephony.Mms.CONTENT_URI,
                arrayOf(Telephony.Mms._ID),
                // Their dates are in seconds.
                "${Telephony.Mms.DATE} >= ? AND ${Telephony.Mms.DATE} <= ?",
                arrayOf((minDate / 1000).toString(), (maxDate / 1000 + 1).toString()),
                "${Telephony.Mms.DATE} DESC",
            )?.use { c -> buildList { while (size < RECENT_MMS && c.moveToNext()) add(c.getLong(0)) } }.orEmpty()
            ids.any { id ->
                resolver.query(
                    Uri.parse("content://mms/part"),
                    arrayOf(Telephony.Mms.Part.TEXT),
                    "${Telephony.Mms.Part.MSG_ID} = ? AND ${Telephony.Mms.Part.CONTENT_TYPE} = 'text/plain'",
                    arrayOf(id.toString()),
                    null,
                )?.use { c ->
                    var same = false
                    while (!same && c.moveToNext()) same = c.getString(0)?.trim() == text
                    same
                } == true
            }
        }.getOrDefault(false)

        /**
         * Sends an SMS or MMS (when `attachments` is non-empty) to `to`, on
         * SIM [sim] (a subscription ID) or the phone's default. Not at all when that SIM is
         * gone: another one would text from a number nobody picked.
         */
        fun send(
            context: Context,
            to: List<String>,
            body: String,
            attachments: List<SmsAttachment> = emptyList(),
            sim: String? = null,
        ): Boolean = try {
            if (!granted(context, Manifest.permission.SEND_SMS) || simGone(context, sim)) {
                false
            } else {
                val cleaned = to.map { it.trim() }.filter { it.isNotEmpty() }
                val recipients = asStored(context, cleaned, sim, preferDirect = cleaned.size < 2 || attachments.isEmpty())
                if (recipients.isEmpty()) {
                    false
                } else {
                    val manager = managerFor(context, sim)
                    if (attachments.isEmpty()) {
                        if (body.isBlank()) {
                            false
                        } else {
                            val parts = manager.divideMessage(body)
                            for (address in recipients) {
                                manager.sendMultipartTextMessage(address, null, parts, null, null)
                            }
                            true
                        }
                    } else {
                        sendMms(context, manager, recipients, body, attachments)
                    }
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "can't send message: ${e.javaClass.name}")
            false
        }

        /**
         * [to] written as the phone's conversations write each number ([SmsAddress.storedForm]), so
         * a text sent from a PC is filed in the conversation it belongs to (#1616): the ones with
         * messages first, of the kind this goes to ([preferDirect]: with one person), then any
         * address the phone knows. Numbers are read as [sim], which sends it, reads them. As it is
         * without access to the messages.
         */
        private fun asStored(context: Context, to: List<String>, sim: String?, preferDirect: Boolean): List<String> {
            if (to.isEmpty() || !canRead(context)) return to
            val canonical = runCatching {
                context.contentResolver.query(
                    Uri.parse("content://mms-sms/canonical-addresses"),
                    arrayOf("_id", "address"),
                    null,
                    null,
                    null,
                )?.use { c ->
                    buildMap {
                        while (c.moveToNext()) c.getString(1)?.let { put(c.getLong(0), it) }
                    }
                }
            }.getOrNull().orEmpty()
            if (canonical.isEmpty()) return to
            val activeRows = runCatching {
                val uri = Uri.parse("content://mms-sms/conversations?simple=true")
                val columns = arrayOf(Telephony.Threads.RECIPIENT_IDS, Telephony.Threads.MESSAGE_COUNT)
                val cursor = runCatching { context.contentResolver.query(uri, columns, null, null, null) }
                    .getOrElse { context.contentResolver.query(uri, arrayOf(Telephony.Threads.RECIPIENT_IDS), null, null, null) }
                cursor?.use { c ->
                    val counted = c.columnCount == columns.size
                    buildList {
                        while (c.moveToNext()) {
                            if (counted && !c.isNull(1) && c.getInt(1) == 0) continue
                            add(c.getString(0))
                        }
                    }
                }
            }.getOrNull()
            val (direct, group) = SmsAddress.activeConversationAddresses(activeRows.orEmpty(), canonical)
            val stored = (if (preferDirect) listOf(direct, group) else listOf(group, direct)) + listOf(canonical.values)
            val country = countryIso(context, sendingSim(sim))
            val e164 = HashMap<String, String?>()
            val international = { number: String ->
                e164.getOrPut(number) { runCatching { PhoneNumberUtils.formatNumberToE164(number, country) }.getOrNull() }
            }
            return to.map { SmsAddress.storedFormIn(it, stored, international) }
        }

        /**
         * One MMS to everyone in [to] (at least two numbers), text only or with
         * [attachments], on SIM [sim] or the default: a group text, so replies
         * go to the group (#720). Android's MMS service files it in the
         * phone's messages, as it does for a picture message.
         */
        fun sendGroup(
            context: Context,
            to: List<String>,
            body: String,
            attachments: List<SmsAttachment> = emptyList(),
            sim: String? = null,
        ): Boolean = try {
            val cleaned = to.map { it.trim() }.filter { it.isNotEmpty() }
            val recipients = asStored(context, cleaned, sim, preferDirect = cleaned.size < 2).distinct()
            when {
                !granted(context, Manifest.permission.SEND_SMS) || simGone(context, sim) -> false
                recipients.size < 2 -> send(context, recipients, body, attachments, sim)
                body.isBlank() && attachments.isEmpty() -> false
                else -> sendMms(context, managerFor(context, sim), recipients, body, attachments)
            }
        } catch (e: Exception) {
            Log.w(TAG, "can't send group message: ${e.javaClass.name}")
            false
        }

        private fun sendMms(
            context: Context,
            manager: SmsManager,
            recipients: List<String>,
            body: String,
            attachments: List<SmsAttachment>,
        ): Boolean {
            val now = System.currentTimeMillis()
            val mmsDir = File(context.cacheDir, MMS_CACHE_DIR).apply { mkdirs() }
            mmsDir.listFiles()?.forEach { f ->
                if (f.name.endsWith(".mms") && now - f.lastModified() > MMS_CACHE_TTL_MS) {
                    f.delete()
                }
            }
            // sendMultimediaMessage reads the file after this returns: two sends in one
            // millisecond must never overwrite each other's PDU or reuse a transaction id.
            val sendId = newMmsSendId(now)
            val pduBytes = buildMmsSendReqPdu(recipients, body, attachments, sendId)
            val pduFile = File(mmsDir, "$sendId.mms")
            pduFile.writeBytes(pduBytes)
            val contentUri = FileProvider.getUriForFile(context, "${context.packageName}.files", pduFile)
            manager.sendMultimediaMessage(context, contentUri, null, null, null)
            return true
        }

        /** A unique MMS transaction/file id for one send started at [now]. */
        internal fun newMmsSendId(now: Long): String = "nl-$now-${UUID.randomUUID()}"

        /**
         * Builds an OMA MMS `M-Send.req` binary PDU (`application/vnd.wap.mms-message`)
         * with `application/vnd.wap.multipart.mixed` parts for optional UTF-8 text and
         * image attachments.
         */
        internal fun buildMmsSendReqPdu(
            to: List<String>,
            body: String,
            attachments: List<SmsAttachment>,
            transactionId: String = "nl-${System.currentTimeMillis()}",
        ): ByteArray {
            val out = ByteArrayOutputStream()
            // X-Mms-Message-Type (0x8C): m-send-req (0x80)
            out.write(0x8C)
            out.write(0x80)
            // X-Mms-Transaction-Id (0x98): text-string + NUL
            out.write(0x98)
            out.write(transactionId.toByteArray(Charsets.US_ASCII))
            out.write(0x00)
            // X-Mms-MMS-Version (0x8D): v1.2 (0x92)
            out.write(0x8D)
            out.write(0x92)
            // From (0x89): value-length 0x01, Insert-address-token (0x81)
            out.write(0x89)
            out.write(0x01)
            out.write(0x81)
            // To (0x97): one per recipient
            for (raw in to) {
                val addr = raw.trim()
                if (addr.isEmpty()) continue
                val formatted = if ('@' in addr || addr.endsWith("/TYPE=PLMN")) addr else "$addr/TYPE=PLMN"
                out.write(0x97)
                out.write(formatted.toByteArray(Charsets.US_ASCII))
                out.write(0x00)
            }
            // Content-Type (0x84): application/vnd.wap.multipart.mixed (0xA3)
            out.write(0x84)
            out.write(0xA3)

            // Multipart body: uintvar count of parts
            val hasText = body.isNotBlank()
            val partCount = (if (hasText) 1 else 0) + attachments.size
            writeUintvar(out, partCount)

            if (hasText) {
                // Content-Type text/plain (0x83) in the general form, with the
                // charset UTF-8 (0x81 = Charset, 0xEA = 106): without it a
                // receiver reads the text as us-ascii, and accents and other
                // scripts arrive garbled.
                val textHeader = byteArrayOf(0x03, 0x83.toByte(), 0x81.toByte(), 0xEA.toByte())
                val textBytes = body.toByteArray(Charsets.UTF_8)
                writeUintvar(out, textHeader.size)
                writeUintvar(out, textBytes.size)
                out.write(textHeader)
                out.write(textBytes)
            }

            for (att in attachments) {
                val mime = att.mime.trim().ifEmpty { "image/jpeg" }
                val mimeHeader = mime.toByteArray(Charsets.US_ASCII) + byteArrayOf(0x00)
                writeUintvar(out, mimeHeader.size)
                writeUintvar(out, att.data.size)
                out.write(mimeHeader)
                out.write(att.data)
            }

            return out.toByteArray()
        }

        /** Encodes a non-negative integer as a WAP WSP `uintvar` (7 bits per byte, MSB continuation). */
        internal fun writeUintvar(out: ByteArrayOutputStream, value: Int) {
            require(value >= 0) { "uintvar must be non-negative" }
            val chunks = IntArray(5)
            var count = 0
            var v = value
            do {
                chunks[count++] = v and 0x7F
                v = v ushr 7
            } while (v > 0)
            for (i in count - 1 downTo 1) {
                out.write(chunks[i] or 0x80)
            }
            out.write(chunks[0])
        }
    }
}
