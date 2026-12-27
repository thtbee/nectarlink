// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ReceivedFolderTest {
    @Test
    fun `the folder is Download Nectarlink, or the app's own on Android 8 and 9`() {
        assertEquals("primary:Download/Nectarlink", ReceivedFolder.documentId(29, "app.nectarlink.android", null))
        assertEquals("primary:Download/Nectarlink/Trip", ReceivedFolder.documentId(34, "app.nectarlink.android", "Trip"))
        assertEquals(
            "primary:Android/data/app.nectarlink.android/files/Download/Nectarlink/Trip/Day 1",
            ReceivedFolder.documentId(28, "app.nectarlink.android", "/Trip/Day 1/"),
        )
        assertEquals("primary:Download/Nectarlink", ReceivedFolder.documentId(34, "app.nectarlink.android", "/"))
    }

    @Test
    fun `files that came in one folder show that folder, anything else Nectarlink itself`() {
        assertEquals("Trip", ReceivedFolder.commonFolder(listOf("Trip", "Trip/Day 1", "Trip/Day 2")))
        assertNull("loose files", ReceivedFolder.commonFolder(listOf(null, null)))
        assertNull("a loose file with a folder", ReceivedFolder.commonFolder(listOf("Trip", null)))
        assertNull("two folders", ReceivedFolder.commonFolder(listOf("Trip", "Work")))
        assertNull(ReceivedFolder.commonFolder(emptyList()))
    }

    @Test
    fun `the picked app gets a folder the way it takes one, or not at all`() {
        val files = "com.example.files/.Main"
        val dir = ReceivedFolder.FOLDER_TYPES[0]
        val resource = "resource/folder"
        val handledBy = mapOf(dir to setOf("other/.A"), resource to setOf(files, "other/.A"))
        // Picked with a type it still takes.
        assertEquals(resource, ReceivedFolder.typeFor(files, resource, handledBy))
        // Picked with one it no longer takes: another it does.
        assertEquals(resource, ReceivedFolder.typeFor(files, dir, handledBy))
        // The system's own type first when it takes several.
        assertEquals(dir, ReceivedFolder.typeFor("other/.A", null, handledBy))
        // Gone, or no longer showing folders: Android's Downloads list instead.
        assertNull(ReceivedFolder.typeFor("gone/.X", resource, handledBy))
    }

    @Test
    fun `a folder in another place is found by its path, and only on Android's own storage`() {
        assertEquals("primary:Documents/Work/Trip", ReceivedFolder.placeAt("Documents/Work/").inside("/Trip/"))
        assertEquals("primary:Trip", ReceivedFolder.placeAt("").inside("Trip"))
        val card = ReceivedFolder.Place("SD card/Films", ReceivedFolder.STORAGE_AUTHORITY, "1A2B-3C4D:Films")
        assertEquals("1A2B-3C4D:Films", card.inside(null))
        assertEquals("1A2B-3C4D:Films/Trip", card.inside("Trip"))
        assertEquals("doc7", ReceivedFolder.Place("Work", "com.termux.documents", "doc7").inside("Trip"))
    }
}
