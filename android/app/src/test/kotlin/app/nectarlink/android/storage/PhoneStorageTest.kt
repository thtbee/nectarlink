// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.storage

import app.nectarlink.core.StorageFailure
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.File
import java.nio.file.Files

class PhoneStorageTest {
    @Test
    fun folderPickerForScopedAndroidTenAndPlay() {
        assertFalse(PhoneStorage.offersAllFiles(play = false, sdk = 29, legacy = false))
        assertTrue(PhoneStorage.offersAllFiles(play = false, sdk = 29, legacy = true))
        assertTrue(PhoneStorage.offersAllFiles(play = false, sdk = 30, legacy = false))
        for (sdk in 26..37) assertFalse(PhoneStorage.offersAllFiles(play = true, sdk = sdk, legacy = true))
    }

    @Test
    fun namesMatchWhateverTheirCaseAndAccentEncoding() {
        assertEquals(PhoneStorage.nameKey("rock"), PhoneStorage.nameKey("Rock"))
        assertEquals(PhoneStorage.nameKey("Canción.mp3"), PhoneStorage.nameKey("canción.MP3"))
        assertFalse(PhoneStorage.nameKey("Cancion.mp3") == PhoneStorage.nameKey("Canción.mp3"))
    }

    @Test
    fun safPathsCompareLikeSharedStorage() {
        assertTrue(PhoneStorage.safPathWithin(listOf("DCIM", "Camera"), listOf("dcim")))
        assertFalse(PhoneStorage.safPathWithin(listOf("DCIM"), listOf("dcim")))
        assertFalse(PhoneStorage.safPathWithin(listOf("DCIM2", "Camera"), listOf("DCIM")))
    }

    @Test
    fun validatesRelativeNamesAndPaths() {
        assertTrue(PhoneStorage.isValidName("notes.txt"))
        assertTrue(PhoneStorage.isValidName(".hidden"))
        assertFalse(PhoneStorage.isValidName(""))
        assertFalse(PhoneStorage.isValidName("."))
        assertFalse(PhoneStorage.isValidName(".."))
        assertFalse(PhoneStorage.isValidName("a/b"))
        assertFalse(PhoneStorage.isValidName("a\\b"))
        assertFalse(PhoneStorage.isValidName("bad\u0000name"))

        assertTrue(PhoneStorage.isValidDirPath(""))
        assertTrue(PhoneStorage.isValidDirPath("DCIM/Camera"))
        assertFalse(PhoneStorage.isValidPath(""))
        assertTrue(PhoneStorage.isValidPath("DCIM/Camera/IMG_001.jpg"))
        assertFalse(PhoneStorage.isValidPath("/etc/passwd"))
        assertFalse(PhoneStorage.isValidPath("DCIM/../secret"))
        assertFalse(PhoneStorage.isValidPath("DCIM/Camera/"))
        assertFalse(PhoneStorage.isValidPath("DCIM//Camera"))
        assertTrue(PhoneStorage.isValidName("é".repeat(127)))
        assertFalse(PhoneStorage.isValidName("é".repeat(128)))
        assertFalse(PhoneStorage.isValidPath((1..33).joinToString("/") { "a" }))
        assertTrue(PhoneStorage.isValidPath((1..32).joinToString("/") { "a" }))
    }

    @Test
    fun resolvesInsideRootAndBlocksPrivateAndTraversalPaths() {
        val temp = Files.createTempDirectory("nectarlink-storage-test").toFile()
        try {
            val root = File(temp, "shared").apply { mkdirs() }
            val outside = File(temp, "outside").apply { mkdirs() }
            val outsideSecret = File(outside, "secret.txt").apply { writeText("secret") }
            val androidData = File(root, "Android/data/app.nectarlink").apply { mkdirs() }
            File(androidData, "private.db").writeText("private")
            val docs = File(root, "Documents").apply { mkdirs() }
            val note = File(docs, "note.txt").apply { writeText("hello") }

            val blocked = listOf(
                File("/data"),
                File(root, "Android/data"),
                File(root, "Android/obb"),
            )

            val resolvedRoot = PhoneStorage.resolveExistingInRoot(root, blocked, "", allowRoot = true)
            assertEquals(root.canonicalFile, resolvedRoot)

            val resolvedNote = PhoneStorage.resolveExistingInRoot(
                root,
                blocked,
                "Documents/note.txt",
                allowRoot = false,
            )
            assertEquals(note.canonicalFile, resolvedNote)

            // Reject traversal & absolute paths
            for (bad in listOf("../outside/secret.txt", "/data/system", "Documents/../../outside/secret.txt")) {
                try {
                    PhoneStorage.resolveExistingInRoot(root, blocked, bad, allowRoot = false)
                    fail("expected Invalid for $bad")
                } catch (_: StorageFailure.Invalid) {
                }
            }

            // Reject blocked Android/data directory
            try {
                PhoneStorage.resolveExistingInRoot(
                    root,
                    blocked,
                    "Android/data/app.nectarlink/private.db",
                    allowRoot = false,
                )
                fail("expected Denied for Android/data")
            } catch (_: StorageFailure.Denied) {
            }

            try {
                PhoneStorage.resolveTargetInRoot(
                    root,
                    blocked,
                    "Android/data/app.nectarlink/new.db",
                )
                fail("expected Denied for target in Android/data")
            } catch (_: StorageFailure.Denied) {
            }

            // If the OS allows creating a symlink and the host JVM's File.canonicalFile
            // follows symlinks (as on Android/Linux; JDK on Windows leaves symlinks
            // unresolved), verify symlink escape is rejected.
            val linkFile = File(docs, "escape.txt")
            val symlinkCreated = runCatching {
                Files.createSymbolicLink(linkFile.toPath(), outsideSecret.toPath())
                true
            }.getOrDefault(false)
            if (symlinkCreated && linkFile.canonicalFile == outsideSecret.canonicalFile) {
                try {
                    PhoneStorage.resolveExistingInRoot(
                        root,
                        blocked,
                        "Documents/escape.txt",
                        allowRoot = false,
                    )
                    fail("expected Denied for symlink escaping root")
                } catch (_: StorageFailure.Denied) {
                }
            }
        } finally {
            temp.deleteRecursively()
        }
    }

    @Test
    fun namesRemovableVolumesWithoutClashing() {
        val sd = File("/storage/1A2B-3C4D")
        val usb = File("/storage/5E6F-7081")
        val other = File("/storage/9999-0000")
        val names = PhoneStorage.volumeNames(
            listOf("SD card" to sd, "SD card" to other, "SanDisk/USB" to usb, "  " to File("/storage/X")),
        ) { it == "SanDiskUSB" }
        assertEquals(listOf("SD card", "SD card (2)", "SanDiskUSB (2)", "SD card (3)"), names.map { it.name })
        assertEquals(listOf(sd, other, usb, File("/storage/X")), names.map { it.dir })
        assertEquals("not known yet", listOf(null, null, null, null), names.map { it.id })
    }

    @Test
    fun locatesPathsOnRemovableVolumesOrInternalStorage() {
        val internal = File("/storage/emulated/0")
        val sd = File("/storage/1A2B-3C4D")
        val volumes = listOf(Volume("SD card", sd))
        assertEquals(internal to "", PhoneStorage.locate(volumes, "", internal))
        assertEquals(internal to "DCIM/Camera", PhoneStorage.locate(volumes, "DCIM/Camera", internal))
        assertEquals(sd to "", PhoneStorage.locate(volumes, "SD card", internal))
        assertEquals(sd to "DCIM/IMG_1.jpg", PhoneStorage.locate(volumes, "SD card/DCIM/IMG_1.jpg", internal))
        // Only a whole first segment names a volume.
        assertEquals(internal to "SD cards/x", PhoneStorage.locate(volumes, "SD cards/x", internal))
    }

    @Test
    fun aCardThatWasTakenOutIsGoneAndNotAFolderToMake() {
        val internal = Files.createTempDirectory("nectarlink-storage-card-test").toFile()
        try {
            val sd = File("/storage/1A2B-3C4D")
            val seen = setOf("SD card")
            assertEquals(
                sd to "Music/a.mp3",
                PhoneStorage.locate(listOf(Volume("SD card", sd)), "SD card/Music/a.mp3", internal, seen),
            )
            for (path in listOf("SD card", "SD card/Music/a.mp3")) {
                try {
                    PhoneStorage.locate(emptyList(), path, internal, seen)
                    fail("$path isn't there")
                } catch (_: StorageFailure.NotFound) {
                    // As expected.
                }
            }
            // Any other name, and a folder of the user's own by that name, are where they were.
            assertEquals(internal to "Music/a.mp3", PhoneStorage.locate(emptyList(), "Music/a.mp3", internal, seen))
            assertTrue(File(internal, "SD card").mkdir())
            assertEquals(internal to "SD card/b", PhoneStorage.locate(emptyList(), "SD card/b", internal, seen))
        } finally {
            internal.deleteRecursively()
        }
    }

    @Test
    fun blocksDeletingOrMovingAncestorsOfBlockedDirectoriesAndSymlinksToBlockedTargets() {
        val temp = Files.createTempDirectory("nectarlink-storage-ancestor-test").toFile()
        try {
            val root = File(temp, "shared").apply { mkdirs() }
            val canonRoot = root.canonicalFile
            val androidDir = File(root, "Android").apply { mkdirs() }
            val androidData = File(androidDir, "data").apply { mkdirs() }
            val appPrivate = File(androidData, "app.nectarlink/secret.txt").apply {
                parentFile?.mkdirs()
                writeText("keep")
            }
            val blocked = listOf(File(root, "Android/data"), File(root, "Android/obb"))

            // `Android` contains `Android/data`, so `containsBlockedDir` is true and `deleteTreeSafely` refuses.
            assertTrue(PhoneStorage.containsBlockedDir(androidDir.canonicalFile, blocked))
            assertFalse(PhoneStorage.deleteTreeSafely(androidDir, canonRoot, blocked))
            assertTrue(appPrivate.exists())

            // If symlink creation is permitted, a symlink to `Android` cannot be used to resolve `link/data/sub`.
            val linkToAndroid = File(root, "link_android")
            val created = runCatching {
                Files.createSymbolicLink(linkToAndroid.toPath(), androidDir.toPath())
                true
            }.getOrDefault(false)
            if (created) {
                // Only assert canonical-path traversal blocking where the host JVM's
                // File.canonicalFile follows symlinks (Android/Linux/macOS; Windows JDK does not).
                if (linkToAndroid.canonicalFile == androidDir.canonicalFile) {
                    try {
                        PhoneStorage.resolveTargetInRoot(root, blocked, "link_android/data/new_folder/file.txt")
                        fail("expected Denied when traversing symlink into non-existent child of blocked dir")
                    } catch (_: StorageFailure.Denied) {
                    }
                }

                // Deleting the symlink deletes the link itself, not the target directory.
                val resolvedLink = PhoneStorage.resolveEntryInRoot(root, blocked, "link_android")
                assertTrue(PhoneStorage.isSymlink(resolvedLink))
                assertTrue(PhoneStorage.deleteTreeSafely(resolvedLink, canonRoot, blocked))
                assertFalse(PhoneStorage.isSymlink(linkToAndroid))
                assertTrue(androidDir.exists())
                assertTrue(appPrivate.exists())
            }
        } finally {
            temp.deleteRecursively()
        }
    }

    @Test
    fun deletingWhatIsAlreadyGoneIsNotFoundAndARefusalStillFails() {
        val temp = Files.createTempDirectory("nectarlink-storage-delete-test").toFile()
        try {
            val root = File(temp, "shared").apply { mkdirs() }
            val canonRoot = root.canonicalFile
            val blocked = listOf(File(root, "Android/data"))
            val file = File(root, "app.xapk").apply { writeText("x") }

            PhoneStorage.deleteEntry(file, canonRoot, blocked)
            assertFalse(file.exists())
            // A second delete of the same file (the PC asks again) is NotFound, which the PC takes as done.
            try {
                PhoneStorage.deleteEntry(file, canonRoot, blocked)
                fail("expected NotFound for a file that's already gone")
            } catch (_: StorageFailure.NotFound) {
            }

            val secret = File(root, "Android/data/app/secret.txt").apply {
                parentFile?.mkdirs()
                writeText("keep")
            }
            try {
                PhoneStorage.deleteEntry(File(root, "Android"), canonRoot, blocked)
                fail("expected a refusal to stay a failure")
            } catch (_: StorageFailure.Failed) {
            }
            assertTrue(secret.exists())
        } finally {
            temp.deleteRecursively()
        }
    }

    @Test
    fun filterPersistedSafEntriesDropsAllWhenPersistedSetIsEmpty() {
        val raw = setOf("Documents|content://tree/docs", "Music|content://tree/music")
        assertTrue(
            PhoneStorage.filterPersistedSafEntries(
                rawEntries = raw,
                persistedUris = emptySet(),
                parseUri = { it },
            ).isEmpty(),
        )
        val partial = PhoneStorage.filterPersistedSafEntries(
            rawEntries = raw,
            persistedUris = setOf("content://tree/music"),
            parseUri = { it },
        )
        assertEquals(listOf("Music" to "content://tree/music"), partial)
    }

    @Test
    fun sanitizeSafFolderNameStripsDelimiterControlCharsAndInvalidNames() {
        assertEquals("Work2026", PhoneStorage.sanitizeSafFolderName("Work|2026"))
        assertEquals("leading", PhoneStorage.sanitizeSafFolderName("|leading"))
        assertEquals("Folder", PhoneStorage.sanitizeSafFolderName("|||"))
        assertEquals("Folder", PhoneStorage.sanitizeSafFolderName("."))
        assertEquals("Folder", PhoneStorage.sanitizeSafFolderName(".."))
        assertEquals("Folder", PhoneStorage.sanitizeSafFolderName("  \u007F  "))
        assertEquals("ab", PhoneStorage.sanitizeSafFolderName("a\u007Fb"))
        assertEquals("sub", PhoneStorage.sanitizeSafFolderName(" /sub\\ "))

        // Long multi-byte emoji names stay valid UTF-8 and leave room for deduplication suffixes.
        val longEmoji = "\uD83D\uDCC1".repeat(80)
        val sanitized = PhoneStorage.sanitizeSafFolderName(longEmoji)
        assertTrue(PhoneStorage.isValidName(sanitized))
        assertTrue(PhoneStorage.isValidName("$sanitized (2)"))
        assertEquals(0, sanitized.length % 2)
    }

    @Test
    fun parseSafEntryRecoversLegacyPipeNamesAndRejectsMalformedEntries() {
        val legacyUri = "content://com.termux.documents/tree/primary%3AWork%7C2026"
        assertEquals("Work|2026" to legacyUri, PhoneStorage.parseSafEntry("Work|2026|$legacyUri"))
        assertEquals("Documents" to "content://tree/docs", PhoneStorage.parseSafEntry("Documents|content://tree/docs"))
        assertEquals(null, PhoneStorage.parseSafEntry("|content://tree/docs"))
        assertEquals(null, PhoneStorage.parseSafEntry("Documents|"))
        assertEquals(null, PhoneStorage.parseSafEntry("NoDelimiter"))
        // A legacy name that starts with a pipe is recovered, not dropped.
        assertEquals("|leading" to "content://tree/x", PhoneStorage.parseSafEntry("|leading|content://tree/x"))
        // The URI scheme matches in any case.
        assertEquals("Work" to "CONTENT://tree/x", PhoneStorage.parseSafEntry("Work|CONTENT://tree/x"))
        // Without a content URI, the first pipe splits the entry.
        assertEquals("Work" to "file:///sdcard/Work", PhoneStorage.parseSafEntry("Work|file:///sdcard/Work"))

        val recovered = PhoneStorage.filterPersistedSafEntries(
            rawEntries = setOf("Work|2026|$legacyUri"),
            persistedUris = setOf(legacyUri),
            parseUri = { it },
        )
        assertEquals(listOf("Work|2026" to legacyUri), recovered)
    }

    @Test
    fun thumbnailsAcceptOnlyPhotoAndVideoExtensions() {
        assertTrue(PhoneStorage.isPhotoExtension("DCIM/Camera/IMG_001.JPG"))
        assertTrue(PhoneStorage.isPhotoExtension("photo.heic"))
        assertTrue(PhoneStorage.isPhotoExtension("shot.webp"))
        assertTrue(PhoneStorage.isVideoExtension("Movies/clip.MP4"))
        assertTrue(PhoneStorage.isVideoExtension("clip.mkv"))

        for (name in listOf(
            "Documents/report.pdf", "Music/song.mp3", "Pictures/vector.svg", ".jpg", "DCIM/.hidden", "README", "trailing.",
        )) {
            assertFalse(name, PhoneStorage.isPhotoExtension(name) || PhoneStorage.isVideoExtension(name))
        }
    }

    @Test
    fun matchesBlockedDirsRegardlessOfCase() {
        val temp = Files.createTempDirectory("nectarlink-storage-case-test").toFile()
        try {
            val root = File(temp, "shared").apply { mkdirs() }
            val canonRoot = root.canonicalFile
            val lowerData = File(root, "android/data/app.nectarlink").apply { mkdirs() }
            File(lowerData, "private.db").writeText("private")
            val blocked = listOf(
                File("/data"),
                File(root, "Android/data"),
                File(root, "Android/obb"),
            )

            assertFalse(PhoneStorage.isInsideRoot(canonRoot, blocked, File(canonRoot, "android/data")))
            assertFalse(PhoneStorage.isInsideRoot(canonRoot, blocked, File(canonRoot, "android/data/app.nectarlink/private.db")))
            assertFalse(PhoneStorage.isInsideRoot(canonRoot, blocked, File(canonRoot, "ANDROID/OBB/pack.obb")))
            assertFalse(PhoneStorage.isInsideRoot(canonRoot, blocked, File(canonRoot, "AnDrOiD/DaTa")))
            assertTrue(PhoneStorage.isInsideRoot(canonRoot, blocked, File(canonRoot, "android/media/photo.jpg")))
            assertTrue(PhoneStorage.isInsideRoot(canonRoot, blocked, File(canonRoot, "android/data2/file.txt")))

            assertTrue(PhoneStorage.containsBlockedDir(File(canonRoot, "android"), blocked))
            assertTrue(PhoneStorage.containsBlockedDir(File(canonRoot, "ANDROID"), blocked))
            assertTrue(PhoneStorage.containsBlockedDir(File(canonRoot, "android/data"), blocked))
            assertTrue(PhoneStorage.containsBlockedDir(File(canonRoot, "ANDROID/OBB"), blocked))
            assertFalse(PhoneStorage.containsBlockedDir(File(canonRoot, "android2"), blocked))
            assertFalse(PhoneStorage.containsBlockedDir(File(canonRoot, "Documents"), blocked))

            try {
                PhoneStorage.resolveExistingInRoot(
                    root,
                    blocked,
                    "android/data/app.nectarlink/private.db",
                    allowRoot = false,
                )
                fail("expected Denied for lowercase android/data")
            } catch (_: StorageFailure.Denied) {
            }

            for (target in listOf("android/data/app.nectarlink/new.db", "ANDROID/OBB/pack.obb")) {
                try {
                    PhoneStorage.resolveTargetInRoot(root, blocked, target)
                    fail("expected Denied for $target")
                } catch (_: StorageFailure.Denied) {
                }
            }
        } finally {
            temp.deleteRecursively()
        }
    }

    @Test
    fun aFolderWatcherReportsOnlyRealChanges() {
        // FileObserver's CREATE, DELETE, MOVED_FROM, MOVED_TO and CLOSE_WRITE.
        val mask = 0x100 or 0x200 or 0x40 or 0x80 or 0x8
        assertTrue(PhoneStorage.isFolderChange(0x100, mask, "photo.jpg"))
        assertTrue(PhoneStorage.isFolderChange(0x8, mask, "notes.txt"))
        // A stopped watcher's IGNORED (0x8000) isn't a change: reporting it made the PC
        // list the folder again and push out the next watcher, without end.
        assertFalse(PhoneStorage.isFolderChange(0x8000, mask, null))
        // Reads aren't changes either.
        assertFalse(PhoneStorage.isFolderChange(0x1, mask, "photo.jpg"))
        assertFalse(PhoneStorage.isFolderChange(0x20, mask, "photo.jpg"))
        // NectarLink's own temporary files don't count.
        assertFalse(PhoneStorage.isFolderChange(0x100, mask, ".nectarlink-part"))
    }

    @Test
    fun uploadsThatBrokeOffAreRemovedAfterADay() {
        val dir = Files.createTempDirectory("staging").toFile()
        try {
            val now = System.currentTimeMillis()
            val peer = File(dir, "pc").apply { mkdirs() }
            val old = File(peer, "old.part").apply { writeText("half") }
            val fresh = File(peer, "fresh.part").apply { writeText("half") }
            assertTrue(old.setLastModified(now - 25L * 60 * 60 * 1000))
            PhoneStorage.removeOldStaged(dir, now)
            assertFalse(old.exists())
            assertTrue("one that may still go on", fresh.exists())
            PhoneStorage.removeOldStaged(File(dir, "missing"), now)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun aCopyReplacesAFileThatWontBeRenamedOnto() {
        val dir = Files.createTempDirectory("swap").toFile()
        try {
            val temp = File(dir, ".nectarlink-part-x-notes.txt").apply { writeText("new") }
            val dest = File(dir, "notes.txt").apply { writeText("old") }
            // Shared storage that refuses a rename onto a file that's there.
            PhoneStorage.swapIn(temp, dest) { from, to -> !to.exists() && from.renameTo(to) }
            assertEquals("new", dest.readText())
            assertFalse(temp.exists())

            val temp2 = File(dir, ".nectarlink-part-y-notes.txt").apply { writeText("newer") }
            // And storage that refuses every rename.
            PhoneStorage.swapIn(temp2, dest) { _, _ -> false }
            assertEquals("newer", dest.readText())
            assertFalse(temp2.exists())
            assertEquals("nothing left behind", listOf("notes.txt"), dir.list()!!.toList())
        } finally {
            dir.deleteRecursively()
        }
    }

    /** A copy that writes part of the file, then fails, as a full or removed SD card does. */
    private val copyFailsOverDest: (File, File) -> Unit = { from, to ->
        if (to.name == "notes.txt" && from.name.startsWith(".nectarlink-part")) {
            to.writeText("ne")
            throw java.io.IOException("No space left on device")
        }
        to.writeBytes(from.readBytes())
    }

    @Test
    fun aFailedOverwriteLeavesTheFileThatWasThere() {
        val dir = Files.createTempDirectory("swap").toFile()
        try {
            val temp = File(dir, ".nectarlink-part-x-notes.txt").apply { writeText("new") }
            val dest = File(dir, "notes.txt").apply { writeText("old") }
            // Storage that refuses every rename, and a write over the file that fails partway.
            try {
                PhoneStorage.swapIn(temp, dest, { _, _ -> false }, copyFailsOverDest)
                fail("the failed write is reported")
            } catch (_: java.io.IOException) {
            }
            assertEquals("old", dest.readText())
            assertEquals("the new copy is left for the caller", "new", temp.readText())
            assertEquals(setOf("notes.txt", temp.name), dir.list()!!.toSet())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun aFailedCopyAfterMovingTheFileAsidePutsItBack() {
        val dir = Files.createTempDirectory("swap").toFile()
        try {
            val temp = File(dir, ".nectarlink-part-x-notes.txt").apply { writeText("new") }
            val dest = File(dir, "notes.txt").apply { writeText("old") }
            // Renames onto a file that's there fail, and the copy can't be renamed at all.
            val rename: (File, File) -> Boolean = { from, to ->
                !to.exists() && !from.name.startsWith(".nectarlink-part") && from.renameTo(to)
            }
            try {
                PhoneStorage.swapIn(temp, dest, rename, copyFailsOverDest)
                fail("the failed write is reported")
            } catch (_: java.io.IOException) {
            }
            assertEquals("old", dest.readText())
            assertEquals(setOf("notes.txt", temp.name), dir.list()!!.toSet())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun theFileThatWasThereIsKeptWhenItCantBePutBack() {
        val dir = Files.createTempDirectory("swap").toFile()
        try {
            val temp = File(dir, ".nectarlink-part-x-notes.txt").apply { writeText("new") }
            val dest = File(dir, "notes.txt").apply { writeText("old") }
            // Every write over notes.txt fails, putting the old file back too.
            val copy: (File, File) -> Unit = { from, to ->
                if (to.name == "notes.txt") throw java.io.IOException("I/O error")
                to.writeBytes(from.readBytes())
            }
            val message = try {
                PhoneStorage.swapIn(temp, dest, { _, _ -> false }, copy)
                null
            } catch (e: java.io.IOException) {
                e.message
            }
            val kept = dir.listFiles()!!.single { it.name.startsWith(".nectarlink-old") }
            assertEquals("old", kept.readText())
            assertTrue(message!!.contains(kept.name))
            assertEquals("new", temp.readText())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun aFailedCopyLeavesNothingWhereNothingWas() {
        val dir = Files.createTempDirectory("swap").toFile()
        try {
            val temp = File(dir, ".nectarlink-part-x-notes.txt").apply { writeText("new") }
            try {
                PhoneStorage.swapIn(temp, File(dir, "notes.txt"), { _, _ -> false }, copyFailsOverDest)
                fail("the failed write is reported")
            } catch (_: java.io.IOException) {
            }
            assertEquals(listOf(temp.name), dir.list()!!.toList())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun aDiskThatSaysNothingHasNoNumbers() {
        val here = PhoneStorage.spaceOn(File(System.getProperty("java.io.tmpdir")!!))!!
        assertTrue(here.total > 0uL && here.free <= here.total)
        assertEquals(null, PhoneStorage.spaceOn(File("/nectarlink/isnt/there")))
    }
}
