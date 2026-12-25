// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SearchTextTest {
    @Test
    fun turkishLettersAreFoundHoweverTheyAreTyped() {
        for (query in listOf("indir", "İndir", "INDIR", "ındır")) {
            assertTrue(query, matchesSearch(query, "İndirilenler"))
        }
        assertTrue(matchesSearch("izin", "İzinler"))
        assertTrue(matchesSearch("isik", "Işık"))
    }

    @Test
    fun marksDontMatterAndOtherScriptsStayThemselves() {
        assertTrue(matchesSearch("grosse", "Größe").not())
        assertTrue(matchesSearch("grö", "Größe"))
        assertTrue(matchesSearch("gro", "Größe"))
        assertTrue(matchesSearch("НАСТРОЙКИ", "настройки"))
        assertTrue(matchesSearch("설정", "알림 설정"))
        assertFalse(matchesSearch("서", "설정"))
    }

    @Test
    fun everyCharacterStaysOneCharacter() {
        for (text in listOf("İndirilenler", "Größe", "Ελληνικά", "알림 설정", "e\u0301te")) {
            assertEquals(text, text.length, foldForSearch(text).length)
        }
    }

    @Test
    fun everyWordHasToBeThere() {
        assertTrue(matchesSearch("desk photo", "photo.jpg", "Desk PC"))
        assertFalse(matchesSearch("desk video", "photo.jpg", "Desk PC"))
        assertTrue(matchesSearch("  ", "anything"))
    }
}
