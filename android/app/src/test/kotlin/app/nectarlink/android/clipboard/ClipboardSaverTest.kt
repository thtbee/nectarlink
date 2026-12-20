// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.clipboard

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.ContentProvider
import android.content.ContentUris
import android.content.ContentValues
import android.content.ContextWrapper
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.net.Uri
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import androidx.core.content.FileProvider
import app.nectarlink.android.photos.RecentPhotos
import java.io.File
import java.time.ZoneOffset
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowLog

@RunWith(RobolectricTestRunner::class)
@Config(
    application = Application::class,
    sdk = [35],
    shadows = [ClipboardSaverTest.ShadowFileProviderPathStrategy::class],
)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ClipboardSaverTest {

    private val samplePng = byteArrayOf(
        0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    )
    private val sampleJpeg = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte(), 0x00, 0x10)
    private val sampleWebp = "RIFF\u0000\u0000\u0000\u0000WEBP".toByteArray(Charsets.US_ASCII)

    @Before
    fun setUp() {
        clearFileProviderCache()
        RecentPhotos.clearIgnoredMediaIdsForTest()
        FakeMediaStoreProvider.reset()
    }

    @After
    fun tearDown() {
        clearFileProviderCache()
        RecentPhotos.clearIgnoredMediaIdsForTest()
        FakeMediaStoreProvider.reset()
    }

    private fun clearFileProviderCache() {
        val field = FileProvider::class.java.getDeclaredField("sCache")
        field.isAccessible = true
        @Suppress("UNCHECKED_CAST")
        val cache = field.get(null) as MutableMap<*, *>
        synchronized(cache) { cache.clear() }
    }

    @Test
    fun `autoSaveImages defaults to false and persists changes`() {
        val context = RuntimeEnvironment.getApplication()
        assertFalse(ClipboardSaver.autoSaveImages(context))

        ClipboardSaver.setAutoSaveImages(context, true)
        assertTrue(ClipboardSaver.autoSaveImages(context))

        ClipboardSaver.setAutoSaveImages(context, false)
        assertFalse(ClipboardSaver.autoSaveImages(context))
    }

    @Test
    fun `normalizeImageMime respects explicit MIME and sniffs magic bytes`() {
        assertEquals("image/jpeg", ClipboardSaver.normalizeImageMime("image/jpg", samplePng))
        assertEquals("image/png", ClipboardSaver.normalizeImageMime("IMAGE/PNG", sampleJpeg))
        assertEquals("image/png", ClipboardSaver.normalizeImageMime(null, samplePng))
        assertEquals("image/jpeg", ClipboardSaver.normalizeImageMime("", sampleJpeg))
        assertEquals("image/webp", ClipboardSaver.normalizeImageMime(null, sampleWebp))
        assertEquals("image/png", ClipboardSaver.normalizeImageMime("text/plain", byteArrayOf(1, 2, 3)))
    }

    @Test
    fun `buildImageFileName produces sortable filename with extension`() {
        // 2026-12-16T10:20:30Z
        val ts = 1797416430_000L
        assertEquals(
            "Clipboard_20261216_102030.jpg",
            ClipboardSaver.buildImageFileName(ts, "jpg", ZoneOffset.UTC),
        )
        assertEquals(
            "Clipboard_20261216_102030.png",
            ClipboardSaver.buildImageFileName(ts, "", ZoneOffset.UTC),
        )
    }

    @Test
    fun `pruneCache enforces file count and byte bounds while keeping newest and keep target`() {
        val context = RuntimeEnvironment.getApplication()
        val dir = File(context.cacheDir, "prune_test_${System.nanoTime()}").apply { mkdirs() }
        try {
            val created = (1..25).map { idx ->
                File(dir, "img_%02d.png".format(idx)).apply {
                    writeBytes(ByteArray(1024) { idx.toByte() })
                    setLastModified(1_000_000L + idx * 1_000L)
                }
            }
            ClipboardSaver.pruneCache(dir, maxFiles = 20, maxBytes = 100L * 1024 * 1024, keep = created.last())
            val remaining = dir.listFiles().orEmpty().map { it.name }.sorted()
            assertEquals(20, remaining.size)
            assertEquals("img_06.png", remaining.first())
            assertEquals("img_25.png", remaining.last())

            // Byte cap trims further, never deleting keep even if keep alone exceeds cap.
            val hugeKeep = File(dir, "keep.png").apply {
                writeBytes(ByteArray(5_000))
                setLastModified(500_000L) // deliberately oldest mtime
            }
            ClipboardSaver.pruneCache(dir, maxFiles = 20, maxBytes = 3_000L, keep = hugeKeep)
            val afterByteCap = dir.listFiles().orEmpty().map { it.name }
            assertEquals(listOf("keep.png"), afterByteCap)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `saveImage on Android 10+ inserts into MediaStore Pictures Nectarlink and ignores echo ID`() {
        val context = RuntimeEnvironment.getApplication()
        val providerInfo = ProviderInfo().apply { authority = MediaStore.AUTHORITY }
        Robolectric.buildContentProvider(FakeMediaStoreProvider::class.java).create(providerInfo)

        val saved = ClipboardSaver.saveImage(context, "image/jpeg", sampleJpeg, timestampMs = 1797416430_000L)
        assertNotNull(saved)
        saved!!
        assertTrue(saved.isImage)
        assertEquals("image/jpeg", saved.mime)
        assertTrue(saved.displayName.startsWith("Clipboard_"))
        assertTrue(saved.displayName.endsWith(".jpg"))

        val inserted = FakeMediaStoreProvider.insertedValues
        assertNotNull(inserted)
        assertEquals(
            "${Environment.DIRECTORY_PICTURES}/${ClipboardSaver.PICTURES_SUBFOLDER}",
            inserted!!.getAsString(MediaStore.MediaColumns.RELATIVE_PATH),
        )
        assertEquals("image/jpeg", inserted.getAsString(MediaStore.MediaColumns.MIME_TYPE))
        assertEquals(0, FakeMediaStoreProvider.lastUpdatedValues?.getAsInteger(MediaStore.MediaColumns.IS_PENDING))
        assertArrayEquals(sampleJpeg, FakeMediaStoreProvider.writtenBytes())

        val mediaId = ContentUris.parseId(saved.uri)
        assertTrue("Saved MediaStore ID should be ignored by RecentPhotos", RecentPhotos.isIgnoredMediaId(mediaId))
        assertTrue(
            "MediaStore ID must be ignored before IS_PENDING is cleared",
            FakeMediaStoreProvider.ignoredAtPendingClear,
        )
    }

    @Test
    fun `saveImage returns null for empty payload`() {
        val context = RuntimeEnvironment.getApplication()
        assertNull(ClipboardSaver.saveImage(context, "image/png", ByteArray(0)))
    }

    @Test
    fun `saveCachedImage reads from clipboard cache and rejects path traversal`() {
        val context = RuntimeEnvironment.getApplication()
        val providerInfo = ProviderInfo().apply { authority = MediaStore.AUTHORITY }
        Robolectric.buildContentProvider(FakeMediaStoreProvider::class.java).create(providerInfo)

        val clipDir = File(context.cacheDir, PhoneClipboard.IMAGE_DIR).apply { mkdirs() }
        val cached = File(clipDir, "Image_12345.png").apply { writeBytes(samplePng) }
        val outside = File(context.cacheDir, "secret.png").apply { writeBytes(samplePng) }
        try {
            assertNull(ClipboardSaver.saveCachedImage(context, "../secret.png", "image/png"))
            assertNull(ClipboardSaver.saveCachedImage(context, "sub/Image_12345.png", "image/png"))
            assertNull(ClipboardSaver.saveCachedImage(context, "..", "image/png"))
            assertNull(ClipboardSaver.saveCachedImage(context, "missing.png", "image/png"))

            val saved = ClipboardSaver.saveCachedImage(context, cached.name, "image/png")
            assertNotNull(saved)
            assertArrayEquals(samplePng, FakeMediaStoreProvider.writtenBytes())
        } finally {
            cached.delete()
            outside.delete()
        }
    }

    @Test
    @Config(application = Application::class, sdk = [28])
    fun `saveImage on Android 9 writes to external Pictures Nectarlink with collision avoidance`() {
        val context = RuntimeEnvironment.getApplication()
        val picturesDir = File(context.getExternalFilesDir(Environment.DIRECTORY_PICTURES), ClipboardSaver.PICTURES_SUBFOLDER)
        picturesDir.deleteRecursively()

        val ts = 1797416430_000L
        val first = ClipboardSaver.saveImage(context, "image/png", samplePng, timestampMs = ts)
        val second = ClipboardSaver.saveImage(context, "image/png", samplePng, timestampMs = ts)
        assertNotNull("first saveImage failed: ${ShadowLog.getLogsForTag("ClipboardSaver")}", first)
        assertNotNull("second saveImage failed: ${ShadowLog.getLogsForTag("ClipboardSaver")}", second)
        assertTrue(first!!.uri.toString().startsWith("content://"))
        assertTrue(second!!.uri.toString().startsWith("content://"))
        assertFalse("Second save with same timestamp should avoid colliding", first.uri == second.uri)
        assertTrue("Second SavedItem displayName should reflect collision suffix", second.displayName.contains("(2)"))
        assertFalse(first.displayName == second.displayName)

        val files = picturesDir.listFiles().orEmpty().sortedBy { it.name }
        assertEquals(2, files.size)
        assertArrayEquals(samplePng, files[0].readBytes())
        assertArrayEquals(samplePng, files[1].readBytes())
        assertTrue(files.any { it.name.contains("(2)") })
    }

    @Test
    @Config(application = Application::class, sdk = [28])
    fun `saveImage on Android 9 fails closed when external pictures dir is null and cleans up on error`() {
        val context = RuntimeEnvironment.getApplication()
        val picturesDir = File(context.getExternalFilesDir(Environment.DIRECTORY_PICTURES), ClipboardSaver.PICTURES_SUBFOLDER)
        picturesDir.deleteRecursively()

        val noExternal = object : ContextWrapper(context) {
            override fun getExternalFilesDir(type: String?): File? = null
        }
        assertNull(ClipboardSaver.saveImage(noExternal, "image/png", samplePng, timestampMs = 1797416430_000L))
        assertFalse(
            "Must not fall back to a relative Nectarlink folder in CWD",
            File(ClipboardSaver.PICTURES_SUBFOLDER).exists(),
        )

        val badAuthority = object : ContextWrapper(context) {
            override fun getPackageName(): String = "app.nectarlink.invalid.authority"
        }
        assertNull(ClipboardSaver.saveImage(badAuthority, "image/png", samplePng, timestampMs = 1797416430_000L))
        assertTrue(
            "Written file must be deleted when FileProvider URI resolution fails",
            picturesDir.listFiles().orEmpty().isEmpty(),
        )
    }

    @Test
    fun `writeImageFile keeps bounded clipboard cache without exceeding MAX_CACHE_FILES`() {
        val context = RuntimeEnvironment.getApplication()
        val clipDir = File(context.cacheDir, PhoneClipboard.IMAGE_DIR)
        clipDir.deleteRecursively()

        var lastFile: File? = null
        repeat(ClipboardSaver.MAX_CACHE_FILES + 5) { idx ->
            val file = PhoneClipboard.writeImageFile(context, "image/png", samplePng + idx.toByte())
            assertNotNull("writeImageFile failed: ${ShadowLog.getLogsForTag("PhoneClipboard")}", file)
            file!!.setLastModified(2_000_000L + idx * 1_000L)
            lastFile = file
        }
        val remaining = clipDir.listFiles().orEmpty()
        assertEquals(ClipboardSaver.MAX_CACHE_FILES, remaining.size)
        assertTrue("Latest written clipboard image must remain cached", lastFile!!.exists())
    }

    @Test
    fun `ClipboardNotifications posts Save prompt and Saved confirmation when permitted`() {
        val context = RuntimeEnvironment.getApplication()
        val manager = context.getSystemService(NotificationManager::class.java)!!
        val shadowNm = shadowOf(manager)

        // Without POST_NOTIFICATIONS on Android 13+, posting returns false cleanly.
        assertFalse(ClipboardNotifications.showSavePrompt(context, "Work PC", "img.png", "image/png"))
        assertTrue(shadowNm.allNotifications.isEmpty())

        shadowOf(context).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        assertTrue(ClipboardNotifications.showSavePrompt(context, "Work PC", "img.png", "image/png"))
        val prompt = shadowNm.allNotifications.single()
        assertEquals("Image copied from Work PC", prompt.extras.getString(Notification.EXTRA_TITLE))
        assertEquals("Save", prompt.actions.single().title.toString())

        assertTrue(
            ClipboardNotifications.showSaved(
                context,
                "Work PC",
                Uri.parse("content://media/external/images/media/101"),
                "image/png",
            ),
        )
        val savedNotif = shadowNm.allNotifications.single()
        assertEquals("Saved to Photos", savedNotif.extras.getString(Notification.EXTRA_TEXT))
        assertEquals("Open", savedNotif.actions.single().title.toString())

        ClipboardNotifications.dismiss(context)
        assertTrue(shadowNm.allNotifications.isEmpty())
    }

    @Test
    fun `saveFileBytes stores non-image bytes in MediaStore Downloads Nectarlink`() {
        val context = RuntimeEnvironment.getApplication()
        val providerInfo = ProviderInfo().apply { authority = MediaStore.AUTHORITY }
        Robolectric.buildContentProvider(FakeMediaStoreProvider::class.java).create(providerInfo)

        val payload = "%PDF-1.4\nhello".toByteArray(Charsets.UTF_8)
        val saved = ClipboardSaver.saveFileBytes(context, "dir/report:1.pdf", "application/pdf", payload)
        assertNotNull(saved)
        saved!!
        assertFalse(saved.isImage)
        assertEquals("report_1.pdf", saved.displayName)
        assertEquals("application/pdf", saved.mime)
        assertEquals(
            "${Environment.DIRECTORY_DOWNLOADS}/Nectarlink",
            FakeMediaStoreProvider.insertedValues?.getAsString(MediaStore.MediaColumns.RELATIVE_PATH),
        )
        assertArrayEquals(payload, FakeMediaStoreProvider.writtenBytes())
        assertNull(ClipboardSaver.saveFileBytes(context, "empty.pdf", "application/pdf", ByteArray(0)))
    }

    /** Minimal MediaStore ContentProvider double for testing Android 10+ MediaStore inserts. */
    class FakeMediaStoreProvider : ContentProvider() {
        override fun onCreate(): Boolean = true

        override fun insert(uri: Uri, values: ContentValues?): Uri {
            insertedValues = values?.let { ContentValues(it) }
            val id = ++nextId
            val dir = context!!.cacheDir.resolve("fake_mediastore").apply { mkdirs() }
            backingFile = File(dir, "item_$id.bin").apply { createNewFile() }
            return ContentUris.withAppendedId(uri, id)
        }

        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
            val file = checkNotNull(backingFile)
            val pfdMode = if (mode.contains("w")) {
                ParcelFileDescriptor.MODE_WRITE_ONLY or ParcelFileDescriptor.MODE_CREATE or ParcelFileDescriptor.MODE_TRUNCATE
            } else {
                ParcelFileDescriptor.MODE_READ_ONLY
            }
            return ParcelFileDescriptor.open(file, pfdMode)
        }

        override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int {
            lastUpdatedValues = values?.let { ContentValues(it) }
            if (values?.getAsInteger(MediaStore.MediaColumns.IS_PENDING) == 0) {
                val id = runCatching { ContentUris.parseId(uri) }.getOrDefault(-1L)
                ignoredAtPendingClear = id > 0L && RecentPhotos.isIgnoredMediaId(id)
            }
            return 1
        }

        override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int {
            backingFile?.delete()
            return 1
        }

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
        ): Cursor? = null

        override fun getType(uri: Uri): String? = insertedValues?.getAsString(MediaStore.MediaColumns.MIME_TYPE)

        companion object {
            var nextId: Long = 100L
            var insertedValues: ContentValues? = null
            var lastUpdatedValues: ContentValues? = null
            var backingFile: File? = null
            var ignoredAtPendingClear: Boolean = false

            fun writtenBytes(): ByteArray = backingFile?.readBytes() ?: ByteArray(0)

            fun reset() {
                nextId = 100L
                insertedValues = null
                lastUpdatedValues = null
                backingFile?.delete()
                backingFile = null
                ignoredAtPendingClear = false
            }
        }
    }

    /**
     * AndroidX `FileProvider.SimplePathStrategy.belongsToRoot` hardcodes POSIX `'/'` when checking
     * canonical paths (`filePath.startsWith(rootPath + '/')`). That works on Android/Linux/macOS,
     * but on Windows hosts `File.getCanonicalPath()` returns `'\'` separators so every root check
     * fails. Normalize separators here while keeping real manifest, XML roots, and containment checks.
     */
    @Implements(className = "androidx.core.content.FileProvider\$SimplePathStrategy")
    class ShadowFileProviderPathStrategy {
        @Implementation
        protected fun belongsToRoot(filePath: String, rootPath: String): Boolean {
            val normalizedFile = filePath.replace(File.separatorChar, '/').removeSuffix("/")
            val normalizedRoot = rootPath.replace(File.separatorChar, '/').removeSuffix("/")
            return normalizedFile.startsWith("$normalizedRoot/")
        }
    }
}
