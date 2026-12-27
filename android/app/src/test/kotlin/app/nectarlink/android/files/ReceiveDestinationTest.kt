// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.app.Application
import android.net.Uri
import app.nectarlink.android.storage.PhoneStorage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The folder picked for received files (#1773): [ReceiveDestination]. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class ReceiveDestinationTest {
    private val context = RuntimeEnvironment.getApplication()
    private val cache = context.cacheDir.resolve("received")
    private val storage = "com.android.externalstorage.documents"

    private fun tree(id: String): Uri = Uri.parse("content://$storage/tree/${Uri.encode(id)}")

    private fun persisted(tree: Uri) =
        context.contentResolver.persistedUriPermissions.any { it.uri == tree && it.isReadPermission && it.isWritePermission }

    @Test
    fun `only a folder on the phone's own storage has a path`() {
        assertEquals("Documents/From PC", ReceiveDestination.pathIn(storage, "primary:Documents/From PC"))
        assertEquals("", ReceiveDestination.pathIn(storage, "primary:"))
        assertEquals("Documents/Work", ReceiveDestination.pathIn(storage, "home:Work"))
        assertEquals("Documents", ReceiveDestination.pathIn(storage, "home:"))
        assertNull("an SD card", ReceiveDestination.pathIn(storage, "1A2B-3C4D:Films"))
        assertNull("another app's folder", ReceiveDestination.pathIn("com.termux.documents", "primary:Work"))
        assertNull(ReceiveDestination.pathIn(storage, "primary:Documents/../Android"))
    }

    @Test
    fun `a folder is called by its storage and path`() {
        assertEquals("SD card/Films", ReceiveDestination.labelFor("SD card", "Films"))
        assertEquals("SD card", ReceiveDestination.labelFor("SD card", ""))
        assertEquals("Documents/Work", ReceiveDestination.labelFor(null, "/Documents/Work/"))
    }

    @Test
    fun `a taken name gets a number before its type`() {
        assertEquals("a.txt", numberedName("a.txt") { false })
        assertEquals("a (3).txt", numberedName("a.txt") { it in setOf("a.txt", "a (2).txt") })
        assertEquals("README (2)", numberedName("README") { it == "README" })
        assertEquals(".env (2)", numberedName(".env") { it == ".env" })
    }

    @Test
    fun `the core receives straight into a picked folder it can write to`() {
        val dir = ReceiveDestination.sharedStorage().resolve("Documents/Work").apply { mkdirs() }
        ReceiveDestination.choose(context, tree("primary:Documents/Work"))
        assertEquals(dir, ReceivedFiles.receiveInto(context))
        assertTrue(ReceivedFiles.isPicked(context, dir))
        assertEquals("Documents/Work", ReceiveDestination.label(context))
        assertEquals("nothing left of the check", emptyList<String>(), dir.list().orEmpty().toList())

        // Removed since: it isn't made again, and the file is copied on from the cache.
        dir.deleteRecursively()
        assertEquals(cache, ReceivedFiles.receiveInto(context))
        assertFalse(ReceivedFiles.isPicked(context, cache))
        assertFalse(dir.exists())

        ReceiveDestination.choose(context, null)
        assertFalse(ReceivedFiles.isPicked(context, ReceivedFiles.receiveInto(context)))
    }

    @Test
    fun `an SD card's folder gets copies`() {
        ReceiveDestination.choose(context, tree("1A2B-3C4D:Films"))
        assertEquals(cache, ReceivedFiles.receiveInto(context))
    }

    @Test
    @Config(sdk = [29])
    fun `a folder on Android 10 gets copies`() {
        ReceiveDestination.sharedStorage().resolve("Documents/Work").mkdirs()
        ReceiveDestination.choose(context, tree("primary:Documents/Work"))
        assertEquals(cache, ReceivedFiles.receiveInto(context))
    }

    @Test
    fun `picking Download Nectarlink is the default again`() {
        ReceiveDestination.choose(context, tree("1A2B-3C4D:Films"))
        ReceiveDestination.choose(context, tree("primary:Download/Nectarlink"))
        assertNull(ReceiveDestination.chosen(context))
        assertNull(ReceiveDestination.label(context))
        assertTrue(ReceiveDestination.reachable(context))
    }

    @Test
    fun `files saved in an earlier folder can still be opened`() {
        val films = tree("1A2B-3C4D:Films")
        PhoneStorage.addSafFolder(context, films)
        ReceiveDestination.choose(context, films)
        ReceiveDestination.choose(context, null)

        PhoneStorage.removeSafFolder(context, "Films")
        OutgoingFiles.adoptGrantForPruning(context, films.toString())
        OutgoingFiles.pruneUnusedGrants(context, emptySet())
        assertTrue(persisted(films))
    }

    @Test
    fun `the user is told once until the folder works again`() {
        ReceiveDestination.choose(context, tree("1A2B-3C4D:Films"))
        assertTrue(ReceiveDestination.tellNow(context))
        assertFalse(ReceiveDestination.tellNow(context))
        ReceiveDestination.worked(context)
        assertTrue(ReceiveDestination.tellNow(context))
        ReceiveDestination.choose(context, tree("1A2B-3C4D:Other"))
        assertTrue("another folder", ReceiveDestination.tellNow(context))
    }

    @Test
    @Config(sdk = [28])
    fun `files go to Download Nectarlink when the picked folder can't be reached`() {
        // No app answers for the card here, as when it's out.
        ReceiveDestination.choose(context, tree("1A2B-3C4D:Films"))
        assertFalse(ReceiveDestination.reachable(context))
        val trip = cache.resolve("Trip/Day 1").apply { mkdirs() }
        val file = trip.resolve("a.txt").apply { writeText("hello") }

        val failed = mutableListOf<java.io.File>()
        val saved = ReceivedFiles.publish(context, listOf(cache.resolve("Trip")), onFailed = failed::add).single()
        assertTrue(failed.isEmpty())
        assertTrue(saved.fellBack)
        assertEquals("Trip/Day 1", saved.folder)
        assertEquals("Download/Nectarlink", saved.place.label)
        assertEquals("hello", context.contentResolver.openInputStream(saved.uri)?.use { it.readBytes().decodeToString() })
        assertFalse(file.exists())
    }
}
