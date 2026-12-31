// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.sms

import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import android.net.Uri
import app.nectarlink.core.SmsPlace
import app.nectarlink.core.SmsThread
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowContentResolver

/** Older conversations, those with somebody, and looking for a text, over a messages store with real SQL. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneSmsHistoryTest {
    /** Android's message store, as far as [PhoneSms] asks it. */
    private class Store(private val db: SQLiteDatabase) : ContentProvider() {
        override fun onCreate() = true
        override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, order: String?): Cursor {
            val path = uri.path.orEmpty()
            val table = when {
                uri.authority == "sms" -> "sms"
                uri.authority == "mms" && path.startsWith("/part") -> "part"
                uri.authority == "mms" -> "pdu"
                path.startsWith("/canonical-addresses") -> "canonical_addresses"
                else -> "threads"
            }
            // Android orders conversations by their date alone, whatever it's asked.
            return db.query(table, projection, selection, args, null, null, if (table == "threads") "date DESC" else order)
        }
        override fun getType(uri: Uri): String? = null
        override fun insert(uri: Uri, values: ContentValues?): Uri? = null
        override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
        override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0
    }

    private lateinit var db: SQLiteDatabase
    private lateinit var sms: PhoneSms

    @Before
    fun fill() {
        db = SQLiteDatabase.create(null)
        db.execSQL("CREATE TABLE threads (_id INTEGER PRIMARY KEY, date INTEGER, recipient_ids TEXT, snippet TEXT, read INTEGER, has_attachment INTEGER, message_count INTEGER)")
        db.execSQL("CREATE TABLE canonical_addresses (_id INTEGER PRIMARY KEY, address TEXT)")
        db.execSQL("CREATE TABLE sms (_id INTEGER PRIMARY KEY, thread_id INTEGER, address TEXT, body TEXT, date INTEGER, type INTEGER, read INTEGER, seen INTEGER, sub_id INTEGER)")
        db.execSQL("CREATE TABLE pdu (_id INTEGER PRIMARY KEY, thread_id INTEGER, date INTEGER, msg_box INTEGER, m_type INTEGER, read INTEGER, seen INTEGER, sub_id INTEGER)")
        db.execSQL("CREATE TABLE part (_id INTEGER PRIMARY KEY, mid INTEGER, ct TEXT, text TEXT, chset INTEGER)")
        person(1, "+1 555 010 0100")
        person(2, "+15550100200")
        person(3, "INFO")
        val store = Store(db)
        for (authority in listOf("sms", "mms", "mms-sms")) ShadowContentResolver.registerProviderInternal(authority, store)
        sms = PhoneSms(RuntimeEnvironment.getApplication()) {}
    }

    @After
    fun close() = db.close()

    private fun person(id: Int, address: String) = db.execSQL("INSERT INTO canonical_addresses VALUES (?, ?)", arrayOf<Any>(id, address))

    private fun thread(id: Int, date: Long, recipients: String, read: Boolean = true, messages: Int = 1) =
        db.execSQL(
            "INSERT INTO threads VALUES (?, ?, ?, ?, ?, 0, ?)",
            arrayOf<Any>(id, date, recipients, "latest of $id", if (read) 1 else 0, messages),
        )

    private fun text(id: Int, thread: Int, body: String, date: Long, type: Int = 1) =
        db.execSQL("INSERT INTO sms VALUES (?, ?, '+15550100', ?, ?, ?, 1, 1, 1)", arrayOf<Any>(id, thread, body, date, type))

    private fun picture(id: Int, thread: Int, words: String, seconds: Long, read: Boolean = true, box: Int = 1) {
        db.execSQL(
            "INSERT INTO pdu VALUES (?, ?, ?, ?, 132, ?, ?, 1)",
            arrayOf<Any>(id, thread, seconds, box, if (read) 1 else 0, if (read) 1 else 0),
        )
        db.execSQL("INSERT INTO part VALUES (?, ?, 'application/smil', '<smil>tea</smil>', NULL)", arrayOf<Any>(id * 10, id))
        db.execSQL("INSERT INTO part VALUES (?, ?, 'text/plain', ?, 106)", arrayOf<Any>(id * 10 + 1, id, words))
        db.execSQL("INSERT INTO part VALUES (?, ?, 'image/jpeg', NULL, NULL)", arrayOf<Any>(id * 10 + 2, id))
    }

    private fun placeOf(thread: SmsThread) = SmsPlace(thread.date, thread.id)

    @Test
    fun everyConversationComesOnceAlsoWhereDatesRepeat() {
        // Three of each date, more than a page.
        for (i in 1..31) thread(i, 1_000L + i / 3, "1")
        thread(50, 1_005, "1", messages = 0)
        val all = mutableListOf<SmsThread>()
        var page = sms.threads(4)
        while (page.isNotEmpty()) {
            all += page
            page = sms.threadsBefore(placeOf(page.last()), 4)
        }
        assertEquals((1..31).toList(), all.map { it.id.toInt() }.sorted())
        assertEquals(all.sortedWith(compareByDescending<SmsThread> { it.date }.thenByDescending { it.id.toInt() }), all)
    }

    @Test
    fun aConversationIsFoundByItsPeopleHoweverTheirNumbersAreWritten() {
        thread(1, 1_000, "1")
        thread(2, 900, "1 2")
        thread(3, 800, "3")
        fun with(vararg people: String) = sms.threadsWith(people.toList()).map { it.id }
        assertEquals(listOf("1"), with("+15550100100"))
        assertEquals("a group isn't with one of them", listOf("2"), with("+1 (555) 010-0200", "+15550100100"))
        assertEquals(listOf("3"), with("info"))
        assertEquals(emptyList<String>(), with("+15550100200"))
        assertEquals(emptyList<String>(), with())
    }

    @Test
    fun aTextIsFoundInTextsPictureMessagesAndGroups() {
        thread(1, 5_000, "1")
        thread(2, 4_000, "1 2", read = false)
        text(1, 1, "Tea at five?", 5_000)
        text(2, 1, "No, coffee", 4_500, type = 2)
        text(3, 1, "more TEA", 3_000, type = 2)
        // Every text in a group is a picture message, here one that isn't read; its layout doesn't count.
        picture(7, 2, "tea for all", 4, read = false)
        picture(8, 2, "nothing", 3)
        val results = sms.search("tea", null, 10)
        assertEquals(listOf("sms:1", "mms:7", "sms:3"), results.found.map { it.message })
        assertEquals(listOf("Tea at five?", "tea for all", "more TEA"), results.found.map { it.text })
        assertEquals(listOf(false, false, true), results.found.map { it.outgoing })
        assertEquals(listOf(5_000L, 4_000L, 3_000L), results.found.map { it.date })
        val group = results.threads.single { it.id == "2" }
        assertEquals(1u, group.unread)
        assertEquals(2, group.addresses.size)
        assertEquals("each once", 2, results.threads.size)
    }

    @Test
    fun aSearchGoesOnAfterItsLastMessage() {
        thread(1, 4_000, "1")
        text(1, 1, "tea", 4_000)
        text(2, 1, "tea", 4_000)
        picture(3, 1, "tea", 4)
        picture(4, 1, "tea", 4)
        text(5, 1, "tea", 3_999)
        val found = mutableListOf<String>()
        var page = sms.search("tea", null, 1).found
        while (page.isNotEmpty()) {
            found += page.map { it.message }
            page = sms.search("tea", page.last().let { SmsPlace(it.date, it.message) }, 1).found
        }
        assertEquals(listOf("mms:4", "mms:3", "sms:2", "sms:1", "sms:5"), found)
    }

    @Test
    fun signsThatMeanSomethingInSqlAreLookedForAsTheyAre() {
        thread(1, 9_000, "1")
        text(1, 1, "50% off", 9_000)
        text(2, 1, "500 off", 8_000)
        text(3, 1, "snake_case", 7_000)
        text(4, 1, "snakeXcase", 6_000)
        text(5, 1, "C:\\temp", 5_000)
        text(6, 1, "it's 'here'", 4_000)
        fun found(text: String) = sms.search(text, null, 10).found.map { it.message }
        assertEquals(listOf("sms:1"), found("50%"))
        assertEquals(listOf("sms:3"), found("e_c"))
        assertEquals(listOf("sms:5"), found(":\\t"))
        assertEquals(listOf("sms:6"), found("'here'"))
    }

    @Test
    fun capitalsOfOtherAlphabetsDontMatter() {
        thread(1, 9_000, "1")
        text(1, 1, "Привет", 9_000)
        text(2, 1, "ну привет", 8_000)
        text(3, 1, "ПРИВЕТ!", 7_000)
        assertEquals(listOf("sms:1", "sms:2", "sms:3"), sms.search("привет", null, 10).found.map { it.message })
        assertEquals(listOf("%tea%"), PhoneSms.likePatterns("tea"))
        assertFalse(PhoneSms.likePatterns("ä").isEmpty())
        assertTrue(PhoneSms.likePatterns("чай").contains("%Чай%"))
    }
}
