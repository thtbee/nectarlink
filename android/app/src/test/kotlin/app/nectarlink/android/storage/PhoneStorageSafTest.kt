// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.storage

import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import app.nectarlink.android.files.OutgoingFiles
import app.nectarlink.core.StorageFailure
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * Verifies SAF folder persistence round-trips cleanly when a provider's tree
 * document ID contains the `|` delimiter (e.g. Termux/ext4 or cloud providers),
 * and that legacy pipe-containing entries remain readable, grant-protected,
 * deduplicated on re-add, and removable.
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneStorageSafTest {

    @Test
    fun `addSafFolder sanitizes pipe delimiter and keeps sibling folders isolated`() {
        val app = RuntimeEnvironment.getApplication()
        val pipeUri = Uri.parse("content://com.termux.documents/tree/primary%3AWork%7C2026")
        val workUri = Uri.parse("content://com.termux.documents/tree/primary%3AWork")

        PhoneStorage.addSafFolder(app, pipeUri)
        PhoneStorage.addSafFolder(app, workUri)

        assertEquals(
            setOf(pipeUri.toString(), workUri.toString()),
            PhoneStorage.safFolderUriStrings(app),
        )
        assertEquals(
            listOf(
                PhoneStorage.SafFolder("Work", workUri),
                PhoneStorage.SafFolder("Work2026", pipeUri),
            ),
            PhoneStorage.safFolders(app),
        )

        // Removing "Work" must not remove or corrupt the sanitized "Work2026" entry.
        PhoneStorage.removeSafFolder(app, "Work")
        assertEquals(setOf(pipeUri.toString()), PhoneStorage.safFolderUriStrings(app))
        assertEquals(
            listOf(PhoneStorage.SafFolder("Work2026", pipeUri)),
            PhoneStorage.safFolders(app),
        )
        assertTrue(app.contentResolver.persistedUriPermissions.any { it.uri == pipeUri && it.isReadPermission })
    }

    @Test
    fun `legacy pipe entry preserves grants across pruning and hands off real URI on removal`() {
        val app = RuntimeEnvironment.getApplication()
        val pipeUri = Uri.parse("content://com.termux.documents/tree/primary%3AWork%7C2026")
        app.contentResolver.takePersistableUriPermission(
            pipeUri,
            Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
        )
        app.getSharedPreferences("nectarlink_storage_saf", Context.MODE_PRIVATE)
            .edit()
            .putStringSet("trees", setOf("Work|2026|$pipeUri"))
            .commit()

        assertEquals(setOf(pipeUri.toString()), PhoneStorage.safFolderUriStrings(app))
        assertEquals(
            listOf(PhoneStorage.SafFolder("Work|2026", pipeUri)),
            PhoneStorage.safFolders(app),
        )

        // OutgoingFiles grant pruning must recognize the legacy entry's real URI and keep the grant.
        OutgoingFiles.adoptGrantForPruning(app, pipeUri.toString())
        assertTrue(OutgoingFiles.pruneUnusedGrants(app, emptySet()))
        assertTrue(app.contentResolver.persistedUriPermissions.any { it.uri == pipeUri && it.isReadPermission })

        // Removing unrelated "Work" must leave the legacy "Work|2026" entry and its permissions intact.
        PhoneStorage.removeSafFolder(app, "Work")
        assertEquals(setOf(pipeUri.toString()), PhoneStorage.safFolderUriStrings(app))
        assertTrue(
            app.contentResolver.persistedUriPermissions.any {
                it.uri == pipeUri && it.isReadPermission && it.isWritePermission
            },
        )

        // Removing by its exact legacy name releases write access and records the real URI for pruning.
        PhoneStorage.removeSafFolder(app, "Work|2026")
        assertEquals(emptySet<String>(), PhoneStorage.safFolderUriStrings(app))
        assertFalse(app.contentResolver.persistedUriPermissions.any { it.uri == pipeUri && it.isWritePermission })
        val trackedGrants = app.getSharedPreferences("send_queue_uri_grants", Context.MODE_PRIVATE)
            .getStringSet("uris", emptySet())
            .orEmpty()
        assertEquals(setOf(pipeUri.toString()), trackedGrants)
    }

    @Test
    fun `two folders that sanitize to the same name get their own names`() {
        val app = RuntimeEnvironment.getApplication()
        val pipeUri = Uri.parse("content://com.termux.documents/tree/primary%3AWork%7C2026")
        val plainUri = Uri.parse("content://com.termux.documents/tree/primary%3AWork2026")

        PhoneStorage.addSafFolder(app, pipeUri)
        PhoneStorage.addSafFolder(app, plainUri)

        assertEquals(
            setOf(
                PhoneStorage.SafFolder("Work2026", pipeUri),
                PhoneStorage.SafFolder("Work2026 (2)", plainUri),
            ),
            PhoneStorage.safFolders(app).toSet(),
        )
    }

    @Test
    fun `re-adding a legacy pipe folder migrates it to a single sanitized entry`() {
        val app = RuntimeEnvironment.getApplication()
        val pipeUri = Uri.parse("content://com.termux.documents/tree/primary%3AWork%7C2026")
        app.getSharedPreferences("nectarlink_storage_saf", Context.MODE_PRIVATE)
            .edit()
            .putStringSet("trees", setOf("Work|2026|$pipeUri"))
            .commit()

        PhoneStorage.addSafFolder(app, pipeUri)

        assertEquals(setOf(pipeUri.toString()), PhoneStorage.safFolderUriStrings(app))
        assertEquals(
            listOf(PhoneStorage.SafFolder("Work2026", pipeUri)),
            PhoneStorage.safFolders(app),
        )
    }

    @Test
    fun `splitSafPath matches SAF roots case-insensitively and preserves exact matches`() {
        val docsUri = Uri.parse("content://com.android.externalstorage.documents/tree/primary%3ADocuments")
        val lowerDocsUri = Uri.parse("content://com.android.externalstorage.documents/tree/primary%3Adocuments")
        val folders = listOf(PhoneStorage.SafFolder("Documents", docsUri))

        val (matched, sub) = PhoneStorage.splitSafPath(folders, "documents/Notes/todo.txt")
        assertEquals(PhoneStorage.SafFolder("Documents", docsUri), matched)
        assertEquals(listOf("Notes", "todo.txt"), sub)

        // When both an exact and a case-variant name exist, the exact match wins.
        val both = listOf(
            PhoneStorage.SafFolder("Documents", docsUri),
            PhoneStorage.SafFolder("documents", lowerDocsUri),
        )
        assertEquals(lowerDocsUri, PhoneStorage.splitSafPath(both, "documents/file.txt").first.uri)

        try {
            PhoneStorage.splitSafPath(folders, "Other/file.txt")
            throw AssertionError("expected StorageFailure.NotFound")
        } catch (_: StorageFailure.NotFound) {
            // expected
        }
    }

    @Test
    fun `a picked folder says which storage it is on`() {
        fun idOf(authority: String, id: String) =
            PhoneStorage.treeStorageId(Uri.parse("content://$authority/tree/${Uri.encode(id)}"))
        val android = "com.android.externalstorage.documents"
        assertEquals(PhoneStorage.INTERNAL_ID, idOf(android, "primary:Documents"))
        assertEquals(PhoneStorage.INTERNAL_ID, idOf(android, "home:Notes"))
        assertEquals("1A2B-3C4D", idOf(android, "1a2b-3c4d:Films"))
        assertEquals(null, idOf(android, "odd"))
        assertEquals("another app's folder", null, idOf("com.termux.documents", "primary:Work"))
    }
}
