// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.LinuxUnlockAttempt
import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaFailure
import app.nectarlink.core.NotificationFailure
import app.nectarlink.core.PhotoAlbum
import app.nectarlink.core.PhotoItem
import app.nectarlink.core.Platform
import app.nectarlink.core.ReadFailure
import app.nectarlink.core.SmsMessage
import app.nectarlink.core.SmsPlace
import app.nectarlink.core.SmsResults
import app.nectarlink.core.SmsThread
import app.nectarlink.core.StorageEntry
import app.nectarlink.core.StorageFailure
import app.nectarlink.core.StorageReadFile
import app.nectarlink.core.StorageWriteDone
import app.nectarlink.core.UnlockRefusal
import java.io.IOException
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class GuardedPlatformTest {
    private fun platformThrowing(error: Throwable): Platform {
        // Dynamic Proxy wraps undeclared checked exceptions (such as UniFFI error
        // subclasses of Exception) in UndeclaredThrowableException, so override the
        // throwing FFI methods directly while delegating fallback methods to Proxy.
        val fallback = Proxy.newProxyInstance(
            Platform::class.java.classLoader,
            arrayOf(Platform::class.java),
        ) { _, _, _ -> throw error } as Platform
        return object : Platform by fallback {
            override fun dismissNotification(key: String): Unit = throw error
            override fun runNotificationAction(key: String, action: String, reply: String?): Unit = throw error
            override fun mediaCommand(player: String, action: MediaAction, position: ULong?): Unit = throw error
            override fun unlockWrap(pc: String, pcName: String, userName: String, user: String, key: ByteArray): ByteArray = throw error
            override fun unlockUnwrap(pc: String, pcName: String, userName: String, user: String, wrapped: ByteArray): ByteArray = throw error
            override fun linuxUnlockEnroll(pc: String, pcName: String, userName: String, uid: UInt, timeoutMs: ULong, attempt: LinuxUnlockAttempt): ByteArray = throw error
            override fun linuxUnlockSign(pc: String, uid: UInt, transcript: ByteArray, attempt: LinuxUnlockAttempt): ByteArray = throw error
            override fun storageList(path: String): List<StorageEntry> = throw error
            override fun storageOpenRead(path: String): StorageReadFile = throw error
            override fun storageWrite(path: String, stagedPath: String, modified: Long?): StorageWriteDone = throw error
            override fun storageMkdir(path: String): Unit = throw error
            override fun storageRename(from: String, to: String, replace: Boolean): Unit = throw error
            override fun storageDelete(path: String, confirmed: Boolean): Unit = throw error
            override fun storageRemoveEmptyFolder(path: String): Unit = throw error
            override fun storageThumb(path: String): ByteArray = throw error
            override fun photoAlbums(): List<PhotoAlbum> = throw error
            override fun photoList(album: String?, before: Long?, beforeId: String, limit: UInt): List<PhotoItem> = throw error
            override fun smsThreads(limit: UInt): List<SmsThread> = throw error
            override fun smsThreadsBefore(before: SmsPlace, limit: UInt): List<SmsThread> = throw error
            override fun smsThreadsWith(people: List<String>): List<SmsThread> = throw error
            override fun smsSearch(text: String, before: SmsPlace?, limit: UInt): SmsResults = throw error
            override fun smsMessages(thread: String, before: Long?, limit: UInt): List<SmsMessage> = throw error
        }
    }

    @Test
    fun `notification callbacks convert unexpected throwables into NotificationFailure Failed and record them`() {
        val recorded = mutableListOf<Pair<String, Throwable>>()
        val guarded = GuardedPlatform(
            platformThrowing(SecurityException("sensitive notification body")),
        ) { what, err -> recorded += what to err }

        val dismissErr = runCatching { guarded.dismissNotification("key-1") }.exceptionOrNull()
        assertTrue(dismissErr is NotificationFailure.Failed)
        assertFalse((dismissErr as NotificationFailure.Failed).reason.contains("sensitive"))

        val actionErr = runCatching { guarded.runNotificationAction("key-1", "0", "secret reply") }.exceptionOrNull()
        assertTrue(actionErr is NotificationFailure.Failed)
        assertFalse((actionErr as NotificationFailure.Failed).reason.contains("secret"))

        assertEquals(listOf("dismissNotification", "runNotificationAction"), recorded.map { it.first })
    }

    @Test
    fun `running out of memory is thrown on after naming the method`() {
        val oom = OutOfMemoryError()
        val fatal = mutableListOf<Pair<String, Throwable>>()
        val caught = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(oom), onFatal = { what, err -> fatal += what to err }) { what, _ ->
            caught += what
        }

        assertSame(oom, runCatching { guarded.photoThumbs(listOf("1")) }.exceptionOrNull())
        assertSame(oom, runCatching { guarded.dismissNotification("key-1") }.exceptionOrNull())
        assertSame(oom, runCatching { guarded.storageList("/") }.exceptionOrNull())

        assertEquals(listOf("photoThumbs", "dismissNotification", "storageList"), fatal.map { it.first })
        assertTrue(fatal.all { it.second === oom })
        assertEquals(emptyList<String>(), caught)
    }

    @Test
    fun `a failing fatal recorder never hides the error`() {
        val oom = OutOfMemoryError()
        val guarded = GuardedPlatform(platformThrowing(oom), onFatal = { _, _ -> throw OutOfMemoryError("again") })
        assertSame(oom, runCatching { guarded.startRinging() }.exceptionOrNull())
    }

    @Test
    fun `notification callbacks catch non-Exception Throwables`() {
        val recorded = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(AssertionError("boom"))) { what, _ ->
            recorded += what
        }

        val err = runCatching { guarded.dismissNotification("key-2") }.exceptionOrNull()
        assertTrue(err is NotificationFailure.Failed)
        assertEquals(listOf("dismissNotification"), recorded)
    }

    @Test
    fun `mediaCommand converts unexpected exception into MediaFailure Failed and records it`() {
        val recorded = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(IllegalStateException("dead binder"))) { what, _ ->
            recorded += what
        }

        val err = runCatching { guarded.mediaCommand("player", MediaAction.PLAY, null) }.exceptionOrNull()
        assertTrue(err is MediaFailure.Failed)
        assertEquals(listOf("mediaCommand"), recorded)
    }

    @Test
    fun `unlock callbacks convert unexpected exceptions into UnlockRefusal Declined and record them`() {
        val recorded = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(RuntimeException("keystore dead"))) { what, _ ->
            recorded += what
        }

        val wrapErr = runCatching { guarded.unlockWrap("pc", "PC", "user", "u", ByteArray(4)) }.exceptionOrNull()
        assertTrue(wrapErr is UnlockRefusal.Declined)

        val unwrapErr = runCatching { guarded.unlockUnwrap("pc", "PC", "user", "u", ByteArray(4)) }.exceptionOrNull()
        assertTrue(unwrapErr is UnlockRefusal.Declined)

        assertEquals(listOf("unlockWrap", "unlockUnwrap"), recorded)
    }

    @Test
    fun `storage callbacks convert unexpected exceptions into StorageFailure Failed and record them`() {
        val recorded = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(SecurityException("provider died"))) { what, _ ->
            recorded += what
        }

        assertTrue(runCatching { guarded.storageList("") }.exceptionOrNull() is StorageFailure.Failed)
        assertTrue(runCatching { guarded.storageOpenRead("a.txt") }.exceptionOrNull() is StorageFailure.Failed)
        assertTrue(runCatching { guarded.storageWrite("a.txt", "/tmp/a", null) }.exceptionOrNull() is StorageFailure.Failed)
        assertTrue(runCatching { guarded.storageMkdir("dir") }.exceptionOrNull() is StorageFailure.Failed)
        assertTrue(runCatching { guarded.storageRename("a", "b", false) }.exceptionOrNull() is StorageFailure.Failed)
        assertTrue(runCatching { guarded.storageDelete("a", false) }.exceptionOrNull() is StorageFailure.Failed)
        assertTrue(runCatching { guarded.storageThumb("a.jpg") }.exceptionOrNull() is StorageFailure.Failed)

        assertEquals(
            listOf("storageList", "storageOpenRead", "storageWrite", "storageMkdir", "storageRename", "storageDelete", "storageThumb"),
            recorded,
        )
    }

    @Test
    fun `photos, texts, calls and contacts that can't be read are an error, not an empty list`() {
        val recorded = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(IllegalStateException("Anna's text"))) { what, _ ->
            recorded += what
        }
        val errors = listOf(
            runCatching { guarded.photoAlbums() }.exceptionOrNull(),
            runCatching { guarded.photoList(null, null, "", 10u) }.exceptionOrNull(),
            runCatching { guarded.smsThreads(10u) }.exceptionOrNull(),
            runCatching { guarded.smsThreadsBefore(SmsPlace(1, "1"), 10u) }.exceptionOrNull(),
            runCatching { guarded.smsThreadsWith(listOf("+15550100")) }.exceptionOrNull(),
            runCatching { guarded.smsSearch("Anna", null, 10u) }.exceptionOrNull(),
            runCatching { guarded.smsMessages("1", null, 10u) }.exceptionOrNull(),
            runCatching { guarded.callLog(null, 10u) }.exceptionOrNull(),
            runCatching { guarded.contacts(null, 0u, 10u) }.exceptionOrNull(),
        )
        for (err in errors) {
            assertTrue(err is ReadFailure.Failed)
            assertFalse((err as ReadFailure.Failed).reason.contains("Anna"))
        }
        assertEquals(listOf("photoAlbums", "photoList", "smsThreads", "smsThreadsBefore", "smsThreadsWith", "smsSearch", "smsMessages", "callLog", "contacts"), recorded)
    }

    @Test
    fun `storage IOExceptions map to StorageFailure Failed without recording crash`() {
        val recorded = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(IOException("disk full: /storage/emulated/0/secret"))) { what, _ ->
            recorded += what
        }

        val errors = listOf(
            runCatching { guarded.storageList("") }.exceptionOrNull(),
            runCatching { guarded.storageOpenRead("a.txt") }.exceptionOrNull(),
            runCatching { guarded.storageWrite("a.txt", "/tmp/a", null) }.exceptionOrNull(),
            runCatching { guarded.storageMkdir("dir") }.exceptionOrNull(),
            runCatching { guarded.storageRename("a", "b", false) }.exceptionOrNull(),
            runCatching { guarded.storageDelete("a", false) }.exceptionOrNull(),
            runCatching { guarded.storageThumb("a.jpg") }.exceptionOrNull(),
        )

        for (err in errors) {
            assertTrue(err is StorageFailure.Failed)
            val reason = (err as StorageFailure.Failed).reason
            assertFalse(reason.contains("disk full"))
            assertFalse(reason.contains("secret"))
        }
        assertTrue(recorded.isEmpty())
    }

    @Test
    fun `typed FFI failures pass through without being recorded as unexpected crashes`() {
        val recorded = mutableListOf<String>()

        val expectedNotif = NotificationFailure.NotFound()
        try {
            GuardedPlatform(platformThrowing(expectedNotif)) { what, _ -> recorded += what }
                .dismissNotification("k")
            fail("expected NotificationFailure.NotFound")
        } catch (e: NotificationFailure.NotFound) {
            assertSame(expectedNotif, e)
        }

        val expectedMedia = MediaFailure.NotFound()
        try {
            GuardedPlatform(platformThrowing(expectedMedia)) { what, _ -> recorded += what }
                .mediaCommand("p", MediaAction.PAUSE, null)
            fail("expected MediaFailure.NotFound")
        } catch (e: MediaFailure.NotFound) {
            assertSame(expectedMedia, e)
        }

        val expectedUnlock = UnlockRefusal.KeyGone()
        try {
            GuardedPlatform(platformThrowing(expectedUnlock)) { what, _ -> recorded += what }
                .unlockUnwrap("pc", "PC", "user", "u", ByteArray(1))
            fail("expected UnlockRefusal.KeyGone")
        } catch (e: UnlockRefusal.KeyGone) {
            assertSame(expectedUnlock, e)
        }

        val expectedStorage = StorageFailure.Denied()
        try {
            GuardedPlatform(platformThrowing(expectedStorage)) { what, _ -> recorded += what }
                .storageList("")
            fail("expected StorageFailure.Denied")
        } catch (e: StorageFailure.Denied) {
            assertSame(expectedStorage, e)
        }

        assertTrue(recorded.isEmpty())
    }

    @Test
    fun `fallback callbacks catch Throwables and return safe defaults`() {
        val recorded = mutableListOf<String>()
        val guarded = GuardedPlatform(platformThrowing(AssertionError("unexpected"))) { what, _ ->
            recorded += what
        }

        guarded.startRinging()
        assertFalse(guarded.setClipboard("hello"))
        assertEquals(emptyList<Any>(), guarded.phoneApps(false))
        assertEquals(emptyList<Any>(), guarded.phoneAppIcons(emptyList()))
        guarded.linuxUnlockForget("pc", null)
        // "Allow once?" that fails to ask refuses (#862).
        assertFalse(guarded.proximityAllowOnce("pc", "Desk", "mirror"))

        assertEquals(
            listOf("startRinging", "setClipboard", "phoneApps", "phoneAppIcons", "linuxUnlockForget", "proximityAllowOnce"),
            recorded,
        )
    }
}
