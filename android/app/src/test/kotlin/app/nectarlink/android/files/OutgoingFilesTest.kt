// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class OutgoingFilesTest {

    @Test
    fun `openResultAndNotify finishes opening every item before onOpened revokes grants`() {
        var grantsAlive = true
        var tooManyCount = 0
        var openedCalls = 0
        val openedOrder = mutableListOf<String>()

        val result = OutgoingFiles.openResultAndNotify(
            open = {
                listOf("img1.jpg", "img2.jpg", "img3.jpg").also { items ->
                    items.forEach { name ->
                        assertTrue("temporary read grant revoked before $name finished opening", grantsAlive)
                        openedOrder += name
                    }
                }
            },
            onTooMany = { tooManyCount++ },
            onOpened = {
                assertEquals(listOf("img1.jpg", "img2.jpg", "img3.jpg"), openedOrder)
                grantsAlive = false
                openedCalls++
            },
        )

        assertEquals(listOf("img1.jpg", "img2.jpg", "img3.jpg"), result)
        assertEquals(0, tooManyCount)
        assertEquals(1, openedCalls)
        assertFalse(grantsAlive)
    }

    @Test
    fun `openResultAndNotify still runs onOpened when TooManyFiles is thrown`() {
        var tooManyCount = 0
        var openedCalls = 0

        val result = OutgoingFiles.openResultAndNotify<String>(
            open = { throw OutgoingFiles.TooManyFiles() },
            onTooMany = { tooManyCount++ },
            onOpened = { openedCalls++ },
        )

        assertNull(result)
        assertEquals(1, tooManyCount)
        assertEquals(1, openedCalls)
    }

    @Test
    fun `openResultAndNotify still runs onOpened and rethrows on unexpected failures`() {
        var tooManyCount = 0
        var openedCalls = 0

        try {
            OutgoingFiles.openResultAndNotify<String>(
                open = { throw IllegalStateException("boom") },
                onTooMany = { tooManyCount++ },
                onOpened = { openedCalls++ },
            )
            fail("expected IllegalStateException to propagate")
        } catch (e: IllegalStateException) {
            assertEquals("boom", e.message)
        }

        assertEquals(0, tooManyCount)
        assertEquals(1, openedCalls)
    }

    @Test
    fun `openResultAndNotify returns opened files even when onOpened throws`() {
        var tooManyCount = 0

        val result = OutgoingFiles.openResultAndNotify(
            open = { listOf("a", "b") },
            onTooMany = { tooManyCount++ },
            onOpened = { throw RuntimeException("ui gone") },
        )

        assertEquals(listOf("a", "b"), result)
        assertEquals(0, tooManyCount)
    }

    @Test
    fun `decideFileSource prefers by-reference URI for regular files with persistable grant`() {
        assertEquals(
            OutgoingFiles.OpenDecision(byReference = true, newlyPersistedGrant = false),
            OutgoingFiles.decideFileSource(
                alreadyPersisted = true,
                persistSucceeded = false,
                isRegularSeekableFile = true,
            ),
        )
        assertEquals(
            OutgoingFiles.OpenDecision(byReference = true, newlyPersistedGrant = true),
            OutgoingFiles.decideFileSource(
                alreadyPersisted = false,
                persistSucceeded = true,
                isRegularSeekableFile = true,
            ),
        )
        assertEquals(
            OutgoingFiles.OpenDecision(byReference = false, newlyPersistedGrant = false),
            OutgoingFiles.decideFileSource(
                alreadyPersisted = false,
                persistSucceeded = false,
                isRegularSeekableFile = true,
            ),
        )
        assertEquals(
            OutgoingFiles.OpenDecision(byReference = false, newlyPersistedGrant = false),
            OutgoingFiles.decideFileSource(
                alreadyPersisted = true,
                persistSucceeded = true,
                isRegularSeekableFile = false,
            ),
        )
    }

    @Test
    fun `unusedGrants keeps active files and trees and releases finished grants`() {
        val treeA = "content://auth/tree/primary%3AVideos"
        val childA = "content://auth/tree/primary%3AVideos/document/primary%3AVideos%2Fclip.mp4"
        val treeB = "content://auth/tree/primary%3ADocuments"
        val file1 = "content://media/document/video%3A1"
        val file2 = "content://media/document/video%3A2"

        val treeKey: (String) -> String? = { raw ->
            val marker = "/tree/"
            val idx = raw.indexOf(marker)
            if (idx < 0) null else raw.substring(idx + marker.length).substringBefore("/")
        }

        val tracked = setOf(treeA, treeB, file1, file2)
        val active = setOf(childA, file1)
        val unused = OutgoingFiles.unusedGrants(tracked, active, treeKey)
        assertEquals(setOf(treeB, file2), unused)
    }

    @Test
    fun `grant bookkeeping keeps concurrent enqueues and LocalSend transfers alive until done`() {
        val tracker = OutgoingFiles.GrantBookkeeping()
        val uriA = "content://media/document/video%3A10"
        val uriB = "content://media/document/video%3A20"
        val uriLs = "content://media/document/video%3A30"
        val safTree = "content://auth/tree/primary%3ADocuments"

        val tokenA = tracker.acquireInFlight(setOf(uriA))
        val tokenB = tracker.acquireInFlight(setOf(uriB))
        val tokenLs = tracker.acquireInFlight(setOf(uriLs))

        // Concurrent enqueue: both A and B remain protected before SQLite enqueue commits.
        assertTrue(uriA in tracker.activeHeldUris())
        assertTrue(uriB in tracker.activeHeldUris())

        // Releasing A after enqueue does not unprotect B.
        tracker.releaseInFlight(tokenA)
        assertFalse(uriA in tracker.activeHeldUris())
        assertTrue(uriB in tracker.activeHeldUris())

        // Binding LocalSend transfer keeps uriLs protected even when sendQueue is empty.
        assertTrue(tracker.bindToTransfer(tokenLs, "ls_abc123"))
        assertTrue(uriLs in tracker.activeHeldUris())
        val tracked = setOf(uriA, uriB, uriLs, safTree)
        val protectedUris = tracker.activeHeldUris() + setOf(safTree)
        val unusedWhileLive = OutgoingFiles.unusedGrants(tracked, protectedUris) { null }
        assertEquals(setOf(uriA), unusedWhileLive)

        // Finishing LocalSend transfer releases its hold and signals pruning.
        assertTrue(tracker.onTransferFinished("ls_abc123"))
        assertFalse(uriLs in tracker.activeHeldUris())

        // Race: if a LocalSend transfer finishes before bindToTransfer runs, no hold leaks.
        val tokenFast = tracker.acquireInFlight(setOf("content://media/document/fast"))
        assertFalse(tracker.onTransferFinished("ls_fast"))
        assertFalse(tracker.bindToTransfer(tokenFast, "ls_fast"))
        assertFalse("content://media/document/fast" in tracker.activeHeldUris())

        tracker.releaseInFlight(tokenB)
        assertTrue(tracker.activeHeldUris().isEmpty())
    }

    @Test
    fun `grant bookkeeping epoch blocks stale sendQueue snapshots and replaceInFlight leaves no gap`() {
        val tracker = OutgoingFiles.GrantBookkeeping()
        val uri1 = "content://media/document/video%3A100"
        val uri2 = "content://media/document/video%3A200"

        // Provisional hold before checking persisted permissions.
        val provisional = tracker.acquireInFlight(setOf(uri1, uri2))
        val epochDuringOpen = tracker.epoch
        assertTrue(tracker.canPruneForEpoch(epochDuringOpen))
        assertTrue(uri1 in tracker.activeHeldUris())
        assertTrue(uri2 in tracker.activeHeldUris())

        // Atomically narrow provisional hold to referenced URIs; epoch advances.
        val finalToken = tracker.replaceInFlight(provisional, setOf(uri1))
        assertFalse(tracker.canPruneForEpoch(epochDuringOpen))
        assertTrue(uri1 in tracker.activeHeldUris())
        assertFalse(uri2 in tracker.activeHeldUris())

        // Simulate `refreshSendQueue` taking a stale `sendQueue` snapshot before `releaseInFlight`.
        val staleSnapshotEpoch = tracker.epoch
        tracker.releaseInFlight(finalToken)
        assertFalse(
            "stale sendQueue snapshot must not prune after hold was released",
            tracker.canPruneForEpoch(staleSnapshotEpoch),
        )
        assertTrue(tracker.canPruneForEpoch(tracker.epoch))
    }

    @Test
    fun `persisted grant quota reserves headroom for PhoneStorage SAF folders`() {
        assertEquals(480, OutgoingFiles.maxPickFilesForApi(30))
        assertEquals(480, OutgoingFiles.maxPickFilesForApi(35))
        assertEquals(96, OutgoingFiles.maxPickFilesForApi(29))
        assertEquals(96, OutgoingFiles.maxPickFilesForApi(26))

        assertEquals(470, OutgoingFiles.persistedGrantBudget(30, existingPersistedCount = 10))
        assertEquals(0, OutgoingFiles.persistedGrantBudget(30, existingPersistedCount = 480))
        assertEquals(0, OutgoingFiles.persistedGrantBudget(30, existingPersistedCount = 512))
        assertEquals(86, OutgoingFiles.persistedGrantBudget(29, existingPersistedCount = 10))
    }

    @Test
    fun `isAllowedShareUri blocks own app authorities unless clipboard cache explicitly opts in`() {
        val pkg = "app.nectarlink.android"
        assertFalse(OutgoingFiles.isAllowedShareUri("content", pkg, pkg))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "$pkg.files", pkg))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "0@$pkg.files", pkg))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "$pkg.adbprobe", pkg))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "$pkg.shizuku", pkg))

        // Clipboard cache read opts into own authority, while still blocking .shizuku and sensitive authorities.
        assertTrue(OutgoingFiles.isAllowedShareUri("content", "$pkg.files", pkg, allowOwnAuthority = true))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "$pkg.shizuku", pkg, allowOwnAuthority = true))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "sms", pkg, allowOwnAuthority = true))
    }

    @Test
    fun `isAppPrivatePath blocks FUSE mount aliases and secondary external volumes`() {
        val pkg = "app.nectarlink.android"
        assertTrue(
            OutgoingFiles.isAppPrivatePath(
                resolvedPath = "/storage/1234-5678/Android/data/$pkg/files/recordings/a.m4a",
                privateDirs = emptyList(),
                appPackage = pkg,
            ),
        )
        assertTrue(
            OutgoingFiles.isAppPrivatePath(
                resolvedPath = "/data/media/0/Android/data/$pkg/files/received/secret.pdf",
                privateDirs = emptyList(),
                appPackage = pkg,
            ),
        )
        assertTrue(
            OutgoingFiles.isAppPrivatePath(
                resolvedPath = "/mnt/pass_through/0/emulated/0/Android/data/$pkg/cache/tmp",
                privateDirs = emptyList(),
                appPackage = pkg,
            ),
        )
        assertTrue(
            OutgoingFiles.isAppPrivatePath(
                resolvedPath = "/data/user/10/$pkg/databases/store.db",
                privateDirs = emptyList(),
                appPackage = pkg,
            ),
        )
        assertFalse(
            OutgoingFiles.isAppPrivatePath(
                resolvedPath = "/storage/emulated/0/Download/video.mp4",
                privateDirs = emptyList(),
                appPackage = pkg,
            ),
        )
        assertFalse(
            OutgoingFiles.isAppPrivatePath(
                resolvedPath = "/storage/emulated/0/Android/data/com.other.app/files/doc.pdf",
                privateDirs = emptyList(),
                appPackage = pkg,
            ),
        )
    }
}
