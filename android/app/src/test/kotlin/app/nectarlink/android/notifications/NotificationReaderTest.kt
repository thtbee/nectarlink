// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.Application
import android.app.Notification
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Intent
import android.os.Bundle
import android.os.Process
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationCompat
import androidx.core.app.Person
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class NotificationReaderTest {

    @Suppress("DEPRECATION")
    private fun sbn(notification: Notification, pkg: String = "com.example.chat"): StatusBarNotification =
        StatusBarNotification(
            pkg,
            pkg,
            1,
            null,
            Process.myUid(),
            0,
            0,
            notification,
            Process.myUserHandle(),
            1_700_000_000_000L,
        )

    @Test
    fun `read handles null extras without throwing`() {
        val context = RuntimeEnvironment.getApplication()
        val reader = NotificationReader(context)
        val notification = Notification().apply {
            extras = null
        }

        assertNull(reader.read(sbn(notification), ranking = null, update = false))
    }

    @Test
    fun `read skips null entries in actions and remoteInputs while keeping indices`() {
        val context = RuntimeEnvironment.getApplication()
        val reader = NotificationReader(context)
        val intent = PendingIntent.getBroadcast(
            context,
            0,
            Intent("app.nectarlink.test.ACTION"),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val freeForm = RemoteInput.Builder("reply").setAllowFreeFormInput(true).build()
        val replyAction = Notification.Action.Builder(null, "Reply", intent)
            .addRemoteInput(freeForm)
            .build()
        // Simulate a vendor ROM returning a sparse RemoteInput array containing null.
        val remoteInputsField = Notification.Action::class.java.getDeclaredField("mRemoteInputs")
            .apply { isAccessible = true }
        remoteInputsField.set(replyAction, arrayOf(null, freeForm))

        val notification = Notification().apply {
            extras = Bundle().apply {
                putCharSequence(Notification.EXTRA_TITLE, "Alice")
                putCharSequence(Notification.EXTRA_TEXT, "Hello")
            }
            actions = arrayOf(null, replyAction)
        }

        val mirrored = reader.read(sbn(notification), ranking = null, update = false)
        assertNotNull(mirrored)
        assertEquals("Alice", mirrored!!.title)
        assertEquals("Hello", mirrored.text)
        assertEquals(1, mirrored.actions.size)
        assertEquals("1:reply", mirrored.actions[0].id)
        assertEquals("Reply", mirrored.actions[0].title)
        assertTrue(mirrored.actions[0].reply)
    }

    /** As Xiaomi's phone app shows a call: Android's Hang up, its own, and Speaker. */
    private fun callButtons(callType: Int?): List<String> {
        val context = RuntimeEnvironment.getApplication()
        val intent = PendingIntent.getBroadcast(
            context,
            0,
            Intent("app.nectarlink.test.ACTION"),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification().apply {
            extras = Bundle().apply {
                putCharSequence(Notification.EXTRA_TITLE, "China Telecom")
                callType?.let { putInt("android.callType", it) }
            }
            actions = arrayOf("Hang up", "Hang up", "Speaker")
                .map { Notification.Action.Builder(null, it, intent).build() }
                .toTypedArray()
        }
        val mirrored = NotificationReader(context).read(sbn(notification, "com.android.incallui"), ranking = null, update = false)
        return mirrored!!.actions.map { "${it.id} ${it.title}" }
    }

    @Test
    fun `a call's Hang up is there once`() {
        assertEquals(listOf("0 Hang up", "2 Speaker"), callButtons(callType = 2))
        // No call: two buttons of the same name may do different things.
        assertEquals(listOf("0 Hang up", "1 Hang up", "2 Speaker"), callButtons(callType = null))
    }

    @Test
    fun `read survives malformed MessagingStyle extras`() {
        val context = RuntimeEnvironment.getApplication()
        val reader = NotificationReader(context)
        val notification = Notification().apply {
            extras = Bundle().apply {
                putString(Notification.EXTRA_TEMPLATE, "android.app.Notification\$MessagingStyle")
                putCharSequence(Notification.EXTRA_TITLE, "Bob")
                putCharSequence(Notification.EXTRA_TEXT, "Fallback text")
                putString(Notification.EXTRA_MESSAGES, "not-a-parcelable-array")
            }
        }

        val mirrored = reader.read(sbn(notification), ranking = null, update = false)
        assertNotNull(mirrored)
        assertEquals("Bob", mirrored!!.title)
        assertEquals("Fallback text", mirrored.text)
    }

    /** One string the core refuses would keep the whole list of notifications from PCs. */
    @Test
    fun `half an emoji is replaced, also one from cutting a long title`() {
        val reader = NotificationReader(RuntimeEnvironment.getApplication())
        val notification = Notification().apply {
            extras = Bundle().apply {
                putCharSequence(Notification.EXTRA_TITLE, "Bob \uD83D")
                putCharSequence(Notification.EXTRA_TEXT, "\uDE00 hi \uD83D\uDE00")
                putCharSequence(Notification.EXTRA_SUB_TEXT, "cut \uD83D")
            }
        }
        val mirrored = reader.read(sbn(notification), ranking = null, update = false)!!
        assertEquals("Bob \uFFFD", mirrored.title)
        assertEquals("\uFFFD hi \uD83D\uDE00", mirrored.text)
        assertEquals("cut \uFFFD", mirrored.sub)

        val group = "a".repeat(NotificationReader.MAX_TITLE_CHARS - 1) + "\uD83D\uDE00"
        val chat = NotificationCompat.Builder(RuntimeEnvironment.getApplication(), "chats")
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setStyle(
                NotificationCompat.MessagingStyle(Person.Builder().setName("Me").build())
                    .setConversationTitle(group)
                    .setGroupConversation(true)
                    .addMessage("hello", 1_700_000_000_000L, Person.Builder().setName("Bob").build()),
            )
            .build()
        val conversation = reader.read(sbn(chat), ranking = null, update = false)!!.conversation!!
        assertEquals(group.dropLast(2) + "\uFFFD", conversation.title)
    }

    private fun chat(vararg messages: NotificationCompat.MessagingStyle.Message): StatusBarNotification {
        val style = NotificationCompat.MessagingStyle(Person.Builder().setName("Me").build())
        messages.forEach { style.addMessage(it) }
        return sbn(
            NotificationCompat.Builder(RuntimeEnvironment.getApplication(), "chats")
                .setSmallIcon(android.R.drawable.ic_dialog_info)
                .setStyle(style)
                .build(),
        )
    }

    private fun message(text: String, from: String?) = NotificationCompat.MessagingStyle.Message(
        text,
        1_700_000_000_000L,
        from?.let { Person.Builder().setName(it).build() },
    )

    @Test
    fun `the user's own message is silent, the other side's isn't`() {
        val reader = NotificationReader(RuntimeEnvironment.getApplication())
        fun read(vararg messages: NotificationCompat.MessagingStyle.Message) =
            reader.read(chat(*messages), ranking = null, update = true, livePost = true)!!

        assertFalse(read(message("Lunch?", "Sam")).silent)
        val answered = read(message("Lunch?", "Sam"), message("Sure", null))
        assertTrue(answered.silent)
        assertTrue(answered.conversation!!.messages.last().selfSent)
        assertTrue("named as the user", read(message("Lunch?", "Sam"), message("Sure", "Me")).silent)
        assertFalse(read(message("Sure", null), message("At one?", "Sam")).silent)
    }

    @Test
    fun `a notification doesn't come up just for the user's own message`() {
        val reader = NotificationReader(RuntimeEnvironment.getApplication())
        // A picture without words: nothing of it goes to Messages on the PC.
        val style = NotificationCompat.MessagingStyle(Person.Builder().setName("Me").build())
            .setConversationTitle("Team")
            .setGroupConversation(true)
            .addMessage(message(" ", null))
        val own = sbn(
            NotificationCompat.Builder(RuntimeEnvironment.getApplication(), "chats")
                .setSmallIcon(android.R.drawable.ic_dialog_info)
                .setStyle(style)
                .build(),
        )
        assertNull(reader.read(own, ranking = null, update = false, livePost = true))
        assertTrue("one that's there follows", reader.read(own, ranking = null, update = true, livePost = true)!!.silent)
        assertNotNull("in the list of what's there", reader.read(own, ranking = null, update = false))
        // A chat goes on, silent: Messages on the PC gets what was written.
        val answered = reader.read(
            chat(message("Lunch?", "Sam"), message("Sure", null)),
            ranking = null,
            update = false,
            livePost = true,
        )!!
        assertTrue(answered.silent)
        assertEquals("Sure", answered.conversation!!.messages.last().text)
    }

    @Test
    fun `another person with the same name but a different key is not the user`() {
        val reader = NotificationReader(RuntimeEnvironment.getApplication())
        val me = Person.Builder().setKey("user-self").setName("Alex").build()
        val other = Person.Builder().setKey("user-other").setName("Alex").build()
        val style = NotificationCompat.MessagingStyle(me)
            .addMessage("Are you free?", 1_700_000_000_000L, other)
        val notification = NotificationCompat.Builder(RuntimeEnvironment.getApplication(), "chats")
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setStyle(style)
            .build()

        val mirrored = reader.read(sbn(notification), ranking = null, update = true, livePost = true)!!
        assertFalse(mirrored.silent)
        val msg = mirrored.conversation!!.messages.single()
        assertFalse(msg.selfSent)
        assertEquals("Alex", msg.sender)
    }

    @Test
    fun `NotificationActions targetFrom skips null entries in actions and remoteInputs`() {
        val context = RuntimeEnvironment.getApplication()
        val intent = PendingIntent.getBroadcast(
            context,
            0,
            Intent("app.nectarlink.test.ACTION"),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val archiveAction = Notification.Action.Builder(null, "Archive", intent).build()
        val freeForm = RemoteInput.Builder("reply").setAllowFreeFormInput(true).build()
        val replyAction = Notification.Action.Builder(null, "Reply", intent)
            .addRemoteInput(freeForm)
            .build()
        val remoteInputsField = Notification.Action::class.java.getDeclaredField("mRemoteInputs")
            .apply { isAccessible = true }
        remoteInputsField.set(replyAction, arrayOf(null, freeForm))

        val notification = Notification().apply {
            actions = arrayOf(null, archiveAction, replyAction)
        }

        val target = NotificationActions.targetFrom(context, sbn(notification))
        assertNotNull(target)
        assertEquals(listOf(1, 2), target!!.actions.map { it.index })
        assertNull(NotificationActions.resolve(target.actions, "0", null))
        assertEquals("Archive", NotificationActions.resolve(target.actions, "1", null)?.title)
        assertEquals("Reply", NotificationActions.resolve(target.actions, "2:reply", "Hello")?.title)
    }

    @Test
    fun `callerName and callerPhoto handle null extras without throwing`() {
        val context = RuntimeEnvironment.getApplication()
        val reader = NotificationReader(context)
        val notification = Notification().apply {
            extras = null
        }

        assertNull(reader.callerName(sbn(notification)))
        assertNull(reader.callerPhoto(sbn(notification)))
    }
}
