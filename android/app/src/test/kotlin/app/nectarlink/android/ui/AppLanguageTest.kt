// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.Locale

class AppLanguageTest {

    @Test
    fun `normalizes Brazilian Portuguese with script and extensions without matching pt-PT or private extensions`() {
        assertEquals("pt-BR", AppLanguage.normalize("pt"))
        assertEquals("pt-BR", AppLanguage.normalize("PT"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-BR"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-br"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-Latn-BR"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-BR-u-ca-gregory"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-Latn-BR-u-hc-h24"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-BR-x-custom"))

        assertEquals("", AppLanguage.normalize("pt-PT"))
        assertEquals("", AppLanguage.normalize("pt-Latn-PT"))
        assertEquals("", AppLanguage.normalize("pt-PT-x-br"))
        assertEquals("", AppLanguage.normalize("pt-x-br"))
        assertEquals("", AppLanguage.normalize("pt-u-rg-brzzzz"))
        assertEquals("", AppLanguage.normalize("pt-AO"))
    }

    @Test
    fun `normalizes other supported languages including regional and legacy Indonesian tags`() {
        assertEquals("zh-CN", AppLanguage.normalize("zh-Hans-CN"))
        assertEquals("zh-CN", AppLanguage.normalize("zh-SG"))
        assertEquals("zh-TW", AppLanguage.normalize("zh-Hant-TW"))
        assertEquals("zh-TW", AppLanguage.normalize("zh-HK"))
        assertEquals("id", AppLanguage.normalize("in-ID"))
        assertEquals("id", AppLanguage.normalize("id-ID"))
        assertEquals("en", AppLanguage.normalize("en-BR"))
        assertEquals("vi", AppLanguage.normalize("vi-VN"))
        assertEquals("", AppLanguage.normalize("sv-SE"))
        assertEquals("", AppLanguage.normalize(""))
    }

    @Test
    fun `normalization is independent of default locale case rules`() {
        val previous = Locale.getDefault()
        try {
            Locale.setDefault(Locale.forLanguageTag("tr-TR"))
            assertEquals("id", AppLanguage.normalize("ID-ID"))
            assertEquals("id", AppLanguage.normalize("IN-ID"))
            assertEquals("vi", AppLanguage.normalize("VI-VN"))
            assertEquals("pt-BR", AppLanguage.normalize("PT-LATN-BR-U-HC-H24"))
        } finally {
            Locale.setDefault(previous)
        }
    }
}
