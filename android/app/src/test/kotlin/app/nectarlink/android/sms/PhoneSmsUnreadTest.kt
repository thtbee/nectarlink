// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.sms

import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import app.nectarlink.core.ReadFailure
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowContentResolver

/** Picture messages and group texts count as unread too: Android keeps them apart from SMS. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneSmsUnreadTest {
    /** A messages store with three unread picture messages, two of them new. */
    private class Mms : ContentProvider() {
        val asked = mutableListOf<Pair<String, List<String>>>()
        override fun onCreate() = true
        override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, order: String?): Cursor {
            asked += selection.orEmpty() to args.orEmpty().toList()
            return MatrixCursor(arrayOf("_id")).apply {
                repeat(if ("seen = 0" in selection.orEmpty()) 2 else 3) { addRow(arrayOf<Any>(it)) }
            }
        }
        override fun getType(uri: Uri): String? = null
        override fun insert(uri: Uri, values: ContentValues?): Uri? = null
        override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
        override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0
    }

    @Test
    fun pictureMessagesOfTheConversationAreCounted() {
        val store = Mms()
        ShadowContentResolver.registerProviderInternal("mms", store)
        val sms = PhoneSms(RuntimeEnvironment.getApplication()) {}
        assertEquals(3u, sms.unreadPictureMessages(5, unseenOnly = false))
        assertEquals(2u, sms.unreadPictureMessages(5, unseenOnly = true))
        for ((selection, args) in store.asked) {
            // Received ones of this conversation, not read.
            assertEquals(listOf("5", "1"), args)
            assertTrue(selection, "read = 0" in selection && "m_type IN (130, 132)" in selection)
        }
        assertFalse("seen" in store.asked.first().first)
    }

    /** A messages store that gives [answer] for everything. */
    private class Store(val answer: () -> Cursor?) : ContentProvider() {
        override fun onCreate() = true
        override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, order: String?): Cursor? =
            answer()
        override fun getType(uri: Uri): String? = null
        override fun insert(uri: Uri, values: ContentValues?): Uri? = null
        override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
        override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0
    }

    @Test
    fun textsThatCantBeReadAreAnErrorAndNotAnEmptyConversation() {
        val none = Store { MatrixCursor(arrayOf("_id")) }
        ShadowContentResolver.registerProviderInternal("mms", none)
        val sms = PhoneSms(RuntimeEnvironment.getApplication()) {}
        ShadowContentResolver.registerProviderInternal("sms", none)
        assertTrue(sms.messages("5", null, 50).isEmpty())
        // Android's message store is restarting: no answer at all.
        ShadowContentResolver.registerProviderInternal("sms", Store { null })
        assertTrue(runCatching { sms.messages("5", null, 50) }.exceptionOrNull() is ReadFailure.Failed)
    }

    /** One picture message, "Dinner?", in both of the store's lists. */
    private class Group : ContentProvider() {
        override fun onCreate() = true
        override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, order: String?): Cursor =
            if (uri.path.orEmpty().contains("part")) {
                MatrixCursor(arrayOf("text")).apply { addRow(arrayOf<Any>("Dinner? ")) }
            } else {
                MatrixCursor(arrayOf("_id")).apply { addRow(arrayOf<Any>(9L)) }
            }
        override fun getType(uri: Uri): String? = null
        override fun insert(uri: Uri, values: ContentValues?): Uri? = null
        override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
        override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0
    }

    @Test
    fun aGroupTextsNotificationIsKnownToBeInTheMessages() {
        ShadowContentResolver.registerProviderInternal("mms", Group())
        val app = RuntimeEnvironment.getApplication()
        assertTrue(PhoneSms.isRecentMms(app, "Dinner?", 0, 60_000))
        assertFalse(PhoneSms.isRecentMms(app, "Lunch?", 0, 60_000))
    }
}
