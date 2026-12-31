// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.Manifest
import android.app.Application
import android.app.DownloadManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.net.Uri
import android.provider.DocumentsContract
import androidx.core.content.FileProvider
import app.nectarlink.android.storage.PhoneStorage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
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

    /** It keeps the folders of the first test that asks, and each test has its own. */
    @Before
    fun forgetFileProviderFolders() {
        val field = FileProvider::class.java.getDeclaredField("sCache")
        field.isAccessible = true
        (field.get(null) as? MutableMap<*, *>)?.clear()
    }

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
        val films = pick("1A2B-3C4D:Films")
        assertTrue(ReceiveDestination.tellNow(context, films))
        assertFalse(ReceiveDestination.tellNow(context, films))
        ReceiveDestination.worked(context, films)
        assertTrue(ReceiveDestination.tellNow(context, films))

        val other = pick("1A2B-3C4D:Other")
        assertTrue("a transfer from before", ReceiveDestination.tellNow(context, films))
        assertTrue("another folder", ReceiveDestination.tellNow(context, other))
        ReceiveDestination.worked(context, films)
        assertFalse("only the folder picked now", ReceiveDestination.tellNow(context, other))
    }

    /** Picks the folder [id] and returns it. */
    private fun pick(id: String): ReceiveDestination.Picked {
        ReceiveDestination.choose(context, tree(id))
        return checkNotNull(ReceiveDestination.current(context))
    }

    /** Takes files into [picked], but not the ones called [refused]. */
    private inner class FakeSaver(picked: ReceiveDestination.Picked, private val refused: String? = null) : ReceiveDestination.Saver {
        val asked = mutableListOf<String>()
        override val place = ReceivedFolder.Place(picked.label, storage, "fake")

        override fun save(file: java.io.File, folder: String?): Uri {
            asked += file.name
            if (file.name == refused) throw java.io.IOException("the card is full")
            return Uri.parse("content://$storage/${file.name}")
        }
    }

    private fun received(vararg names: String): List<java.io.File> =
        names.map { name -> cache.apply { mkdirs() }.resolve(name).apply { writeText(name) } }

    @Test
    fun `a transfer keeps the folder that was picked when it began`() {
        val films = pick("1A2B-3C4D:Films")
        ReceiveStarts.note(context, "film")
        val other = pick("1A2B-3C4D:Other")
        // It goes on, maybe after the app ended.
        ReceiveStarts.note(context, "film")
        ReceiveStarts.note(context, "song")
        ReceiveDestination.choose(context, null)
        ReceiveStarts.note(context, "page")
        val now = pick("1A2B-3C4D:Now")

        assertEquals(films, ReceiveStarts.of(context, "film"))
        assertEquals(other, ReceiveStarts.of(context, "song"))
        assertNull("Download/Nectarlink", ReceiveStarts.of(context, "page"))
        assertEquals("not seen beginning", now, ReceiveStarts.of(context, "unknown"))
        ReceiveStarts.forget(context, "film")
        assertEquals(now, ReceiveStarts.of(context, "film"))
    }

    @Test
    fun `transfers nobody goes on with are forgotten`() {
        val day = 24L * 60 * 60 * 1000
        pick("1A2B-3C4D:Films")
        ReceiveStarts.note(context, "old", now = 100 * day)
        ReceiveStarts.note(context, "newer", now = 105 * day)
        ReceiveStarts.note(context, "new", now = 109 * day)
        val kept = context.getSharedPreferences("receive_starts", android.content.Context.MODE_PRIVATE).all.keys
        assertEquals(setOf("newer", "new"), kept)
    }

    @Test
    fun `files go to the folder of their transfer, not the one picked now`() {
        val films = pick("1A2B-3C4D:Films")
        assertTrue(ReceiveDestination.tellNow(context, films))
        val other = pick("1A2B-3C4D:Other")
        assertTrue(ReceiveDestination.tellNow(context, other))

        val saver = FakeSaver(films)
        val asked = mutableListOf<ReceiveDestination.Picked>()
        val saved = ReceivedFiles.publish(context, received("a.txt"), films, saverFor = { asked += it; saver }).single()
        assertEquals(listOf(films), asked)
        assertEquals(films.label, saved.place.label)
        assertFalse(saved.fellBack)
        assertFalse("the folder picked now took nothing", ReceiveDestination.tellNow(context, other))

        ReceivedFiles.publish(context, received("b.txt"), other, saverFor = { FakeSaver(it) }).single()
        assertTrue(ReceiveDestination.tellNow(context, other))
    }

    @Test
    @Config(sdk = [28])
    fun `once the picked folder fails, the rest goes to the usual place too`() {
        val usual = ReceivedFolder.ownPlace(context).label
        val films = pick("1A2B-3C4D:Films")
        val saver = FakeSaver(films, refused = "b.txt")
        val failed = mutableListOf<java.io.File>()
        val files = received("a.txt", "b.txt", "c.txt")
        val saved = ReceivedFiles.publish(context, files, films, saverFor = { saver }, onFailed = failed::add)

        assertTrue(failed.isEmpty())
        assertEquals("not tried again", listOf("a.txt", "b.txt"), saver.asked)
        assertEquals(listOf(false, true, true), saved.map { it.fellBack })
        assertEquals(listOf(films.label, usual, usual), saved.map { it.place.label })

        // Home, the notification's text and its Show in folder all go by this one.
        assertEquals(usual, ReceivedFiles.placeOf(saved)?.label)
        ReceivedFiles.noteSavedIn("mixed", saved)
        assertEquals(usual, ReceivedFiles.savedIn.value["mixed"])
        assertEquals("all on the card", films.label, ReceivedFiles.placeOf(saved.take(1))?.label)
        assertNull(ReceivedFiles.placeOf(emptyList()))
    }

    @Test
    @Config(sdk = [28])
    fun `Android 8 and 9 say which Downloads folder it is, and use the real one when they may`() {
        val own = "Android/data/${context.packageName}/files/Download/Nectarlink"
        val before = ReceivedFiles.publish(context, received("a.txt"), null).single()
        assertEquals(own, before.place.label)
        assertEquals("primary:$own", ReceivedFolder.defaultPlace(context).inside(null))
        assertTrue(ReceivedFiles.keepsInOwnFolder(context))

        shadowOf(context).grantPermissions(Manifest.permission.WRITE_EXTERNAL_STORAGE)
        assertFalse(ReceivedFiles.keepsInOwnFolder(context))
        val after = ReceivedFiles.publish(context, received("b.txt"), null).single()
        assertEquals("Download/Nectarlink", after.place.label)
        assertEquals("b.txt", ReceiveDestination.sharedStorage().resolve("Download/Nectarlink").list()?.single())
        // What's in the app's own folder stays there and still opens.
        for (saved in listOf(before, after)) {
            assertEquals(saved.name, context.contentResolver.openInputStream(saved.uri)?.use { it.readBytes().decodeToString() })
        }
    }

    @Test
    fun `only what's in the picked folder counts as put there`() {
        val work = pick("primary:Documents/Work")
        val shared = ReceiveDestination.sharedStorage()
        assertTrue(ReceiveDestination.holds(work, shared.resolve("Documents/Work/Trip/a.txt")))
        assertFalse(ReceiveDestination.holds(work, shared.resolve("Documents/Work 2/a.txt")))
        assertFalse(ReceiveDestination.holds(work, shared.resolve("Download/Nectarlink/a.txt")))
        assertFalse(ReceiveDestination.holds(pick("1A2B-3C4D:Films"), shared.resolve("Films/a.txt")))
    }

    @Test
    @Config(sdk = [28])
    fun `files go to the usual place when the picked folder can't be reached`() {
        // No app answers for the card here, as when it's out.
        ReceiveDestination.choose(context, tree("1A2B-3C4D:Films"))
        assertFalse(ReceiveDestination.reachable(context))
        val trip = cache.resolve("Trip/Day 1").apply { mkdirs() }
        val file = trip.resolve("a.txt").apply { writeText("hello") }

        val failed = mutableListOf<java.io.File>()
        val saved = ReceivedFiles.publish(context, listOf(cache.resolve("Trip")), ReceiveDestination.current(context), onFailed = failed::add).single()
        assertTrue(failed.isEmpty())
        assertTrue(saved.fellBack)
        assertEquals("Trip/Day 1", saved.folder)
        assertEquals(ReceivedFolder.ownPlace(context).label, saved.place.label)
        assertEquals("hello", context.contentResolver.openInputStream(saved.uri)?.use { it.readBytes().decodeToString() })
        assertFalse(file.exists())
    }

    @Test
    fun `Show in folder resolves FileProvider shared URIs to their picked folder`() {
        val dir = ReceiveDestination.sharedStorage().resolve("Documents/From PC").apply { mkdirs() }
        val file = dir.resolve("archive.bin").apply { writeText("ok") }
        val sharedUri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        assertEquals(ReceivedFolder.placeAt("Documents/From PC"), ReceivedFolder.placeOf(context, sharedUri.toString()))

        val rootFile = ReceiveDestination.sharedStorage().resolve("root.bin").apply { writeText("ok") }
        val rootUri = FileProvider.getUriForFile(context, "${context.packageName}.files", rootFile)
        assertEquals(ReceivedFolder.placeAt(""), ReceivedFolder.placeOf(context, rootUri.toString()))

        val defaultDir = ReceiveDestination.sharedStorage().resolve(ReceivedFolder.DEFAULT_FOLDER).apply { mkdirs() }
        val defaultFile = defaultDir.resolve("a.bin").apply { writeText("ok") }
        val defaultUri = FileProvider.getUriForFile(context, "${context.packageName}.files", defaultFile)
        assertEquals(ReceivedFolder.defaultPlace(context), ReceivedFolder.placeOf(context, defaultUri.toString()))
        assertEquals(
            ReceivedFolder.defaultPlace(context),
            ReceivedFolder.placeOf(context, "content://${context.packageName}.files/shared/Download/Nectarlink/a.bin"),
        )

        val traversal = "content://${context.packageName}.files/shared/Documents/../Android/secret.bin"
        assertEquals(ReceivedFolder.defaultPlace(context), ReceivedFolder.placeOf(context, traversal))
        val encodedTraversal = "content://${context.packageName}.files/shared/Documents%2F..%2FAndroid/secret.bin"
        assertEquals(ReceivedFolder.defaultPlace(context), ReceivedFolder.placeOf(context, encodedTraversal))
        val dotDotLeaf = "content://${context.packageName}.files/shared/.."
        assertEquals(ReceivedFolder.defaultPlace(context), ReceivedFolder.placeOf(context, dotDotLeaf))
    }

    private fun installFolderApp(component: ComponentName, mimeType: String = "vnd.android.document/directory") {
        shadowOf(context.packageManager).installPackage(
            PackageInfo().apply {
                packageName = component.packageName
                applicationInfo = ApplicationInfo().apply {
                    packageName = component.packageName
                    flags = ApplicationInfo.FLAG_INSTALLED
                }
            },
        )
        shadowOf(context.packageManager).addOrUpdateActivity(
            ActivityInfo().apply {
                packageName = component.packageName
                name = component.className
                exported = true
            },
        )
        shadowOf(context.packageManager).addIntentFilterForActivity(
            component,
            IntentFilter(Intent.ACTION_VIEW).apply {
                addCategory(Intent.CATEGORY_DEFAULT)
                addDataScheme("content")
                addDataType(mimeType)
            },
        )
    }

    @Test
    @Config(sdk = [28])
    fun `Android 8 and 9 received folders open directly in a folder app when available`() {
        installFolderApp(ComponentName("com.example.files", "com.example.files.FolderActivity"))

        val ownIntent = ReceivedFolder.intent(context, null)
        assertEquals(Intent.ACTION_VIEW, ownIntent.action)
        assertEquals("vnd.android.document/directory", ownIntent.type)
        assertEquals(
            DocumentsContract.buildDocumentUri(ReceivedFolder.STORAGE_AUTHORITY, ReceivedFolder.ownPlace(context).documentId),
            ownIntent.data,
        )

        // With storage permission, received files live in public Download/Nectarlink and open there directly.
        shadowOf(context).grantPermissions(Manifest.permission.WRITE_EXTERNAL_STORAGE)
        val defaultIntent = ReceivedFolder.intent(context, null)
        assertEquals(Intent.ACTION_VIEW, defaultIntent.action)
        assertEquals("vnd.android.document/directory", defaultIntent.type)
        assertEquals(
            DocumentsContract.buildDocumentUri(ReceivedFolder.STORAGE_AUTHORITY, "primary:${ReceivedFolder.DEFAULT_FOLDER}"),
            defaultIntent.data,
        )
    }

    @Test
    fun `default Download folder and subfolder open directly in a folder app when no app is picked`() {
        installFolderApp(ComponentName("com.example.files", "com.example.files.FolderActivity"))

        val rootIntent = ReceivedFolder.intent(context, null)
        assertEquals(Intent.ACTION_VIEW, rootIntent.action)
        assertEquals("vnd.android.document/directory", rootIntent.type)
        assertNull(rootIntent.component)
        assertEquals(
            DocumentsContract.buildDocumentUri(ReceivedFolder.STORAGE_AUTHORITY, "primary:${ReceivedFolder.DEFAULT_FOLDER}"),
            rootIntent.data,
        )

        val subIntent = ReceivedFolder.intent(context, "Trip")
        assertEquals(Intent.ACTION_VIEW, subIntent.action)
        assertEquals("vnd.android.document/directory", subIntent.type)
        assertEquals(
            DocumentsContract.buildDocumentUri(ReceivedFolder.STORAGE_AUTHORITY, "primary:${ReceivedFolder.DEFAULT_FOLDER}/Trip"),
            subIntent.data,
        )
    }

    @Test
    fun `default Download folder falls back to Android Downloads when no folder app is installed`() {
        val intent = ReceivedFolder.intent(context, "Trip")
        assertEquals(DownloadManager.ACTION_VIEW_DOWNLOADS, intent.action)
    }

    @Test
    fun `gone picked app falls back to another folder app for the default Download folder`() {
        val gone = ComponentName("com.example.gone", "com.example.gone.Files")
        context.getSharedPreferences("transfers", Context.MODE_PRIVATE)
            .edit()
            .putString("folder_app", gone.flattenToString())
            .putString("folder_app_type", "vnd.android.document/directory")
            .commit()

        installFolderApp(ComponentName("com.example.other", "com.example.other.FolderActivity"), "resource/folder")

        val intent = ReceivedFolder.intent(context, null)
        assertEquals(Intent.ACTION_VIEW, intent.action)
        assertEquals("resource/folder", intent.type)
        assertNull(intent.component)
        assertEquals(
            DocumentsContract.buildDocumentUri(ReceivedFolder.STORAGE_AUTHORITY, "primary:${ReceivedFolder.DEFAULT_FOLDER}"),
            intent.data,
        )
    }

    @Test
    fun `unpicked default prefers Google Files over AOSP Files and other folder apps`() {
        val other = ComponentName("com.example.files", "com.example.files.FolderActivity")
        val aospFiles = ComponentName("com.android.documentsui", "com.android.documentsui.files.FilesActivity")
        val googleFiles = ComponentName("com.google.android.documentsui", "com.android.documentsui.files.FilesActivity")
        installFolderApp(other)
        installFolderApp(aospFiles)
        installFolderApp(googleFiles)

        val intent = ReceivedFolder.intent(context, "Trip")
        assertEquals(Intent.ACTION_VIEW, intent.action)
        assertEquals("vnd.android.document/directory", intent.type)
        assertEquals(googleFiles, intent.component)
        assertEquals(
            DocumentsContract.buildDocumentUri(ReceivedFolder.STORAGE_AUTHORITY, "primary:${ReceivedFolder.DEFAULT_FOLDER}/Trip"),
            intent.data,
        )
    }

    @Test
    fun `unpicked default prefers AOSP Files over other folder apps when Google Files is absent`() {
        val other = ComponentName("com.example.files", "com.example.files.FolderActivity")
        val aospFiles = ComponentName("com.android.documentsui", "com.android.documentsui.files.FilesActivity")
        installFolderApp(other)
        installFolderApp(aospFiles)

        val intent = ReceivedFolder.intent(context, null)
        assertEquals(Intent.ACTION_VIEW, intent.action)
        assertEquals("vnd.android.document/directory", intent.type)
        assertEquals(aospFiles, intent.component)
        assertEquals(
            DocumentsContract.buildDocumentUri(ReceivedFolder.STORAGE_AUTHORITY, "primary:${ReceivedFolder.DEFAULT_FOLDER}"),
            intent.data,
        )
    }

    @Test
    fun `Show in folder finds the folder a file came in`() {
        val address = "content://${context.packageName}.files/downloads/Trip/Day 1/a.jpg"
        assertEquals("primary:Download/Nectarlink/Trip/Day 1", ReceivedFolder.placeOf(context, address).documentId)
        val path = ReceiveDestination.sharedStorage().resolve("Download/Nectarlink/Trip/a.jpg").path
        assertEquals("primary:Download/Nectarlink/Trip", ReceivedFolder.placeOf(context, path).documentId)
        val traversal = "content://${context.packageName}.files/downloads/../../a.jpg"
        assertEquals(ReceivedFolder.defaultPlace(context), ReceivedFolder.placeOf(context, traversal))
    }
}
