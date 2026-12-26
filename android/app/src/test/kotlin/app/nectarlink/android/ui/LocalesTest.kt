// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/**
 * The languages the app offers (res/xml/locales_config.xml) are the ones its own picker
 * lists, and each is fully translated. Languages still being translated may sit in res/
 * partly done (lint's MissingTranslation is off for that); they just aren't offered yet.
 */
class LocalesTest {

    private companion object {
        val OLD_CODES = mapOf("id" to "in", "he" to "iw", "yi" to "ji")
    }

    private val res: File = listOf(File("src/main/res"), File("app/src/main/res"), File("android/app/src/main/res"))
        .firstOrNull { it.isDirectory }
        ?: error("Could not locate src/main/res from ${File(".").absolutePath}")

    private fun offered(): List<String> {
        val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(File(res, "xml/locales_config.xml"))
        val nodes = doc.getElementsByTagName("locale")
        return (0 until nodes.length).map { (nodes.item(it) as Element).getAttribute("android:name") }
    }

    /**
     * A BCP 47 tag's resource folder: "zh-CN" is values-zh-rCN, "de" is values-de. Android looks for
     * three languages under the codes they had before 1989 (`ResourcesImpl.adjustLanguageTag`), and
     * finds nothing in a folder with the new one.
     */
    private fun valuesFolder(tag: String): String {
        val parts = tag.split('-')
        val language = OLD_CODES[parts[0]] ?: parts[0]
        return if (parts.size == 1) "values-$language" else "values-$language-r${parts[1]}"
    }

    @Test
    fun `no language sits in a folder Android never looks in`() {
        assertEquals("values-in", valuesFolder("id"))
        val folders = res.list().orEmpty().filter { it.startsWith("values-") }
        assertEquals(emptyList<String>(), folders.filter { it.removePrefix("values-").substringBefore('-') in OLD_CODES })
    }

    /** The translatable strings of a strings.xml, and its plurals by quantity. */
    private fun texts(file: File): Pair<Map<String, String>, Map<String, Map<String, String>>> {
        val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file)
        val strings = linkedMapOf<String, String>()
        val stringNodes = doc.getElementsByTagName("string")
        for (i in 0 until stringNodes.length) {
            val el = stringNodes.item(i) as Element
            if (el.getAttribute("translatable") == "false") continue
            strings[el.getAttribute("name")] = el.textContent
        }
        val plurals = linkedMapOf<String, Map<String, String>>()
        val pluralNodes = doc.getElementsByTagName("plurals")
        for (i in 0 until pluralNodes.length) {
            val el = pluralNodes.item(i) as Element
            if (el.getAttribute("translatable") == "false") continue
            val items = el.getElementsByTagName("item")
            plurals[el.getAttribute("name")] = (0 until items.length).map { items.item(it) as Element }
                .associate { it.getAttribute("quantity") to it.textContent }
        }
        return strings to plurals
    }

    @Test
    fun `the app's language picker offers exactly the languages Android is told about`() {
        assertEquals(offered(), AppLanguage.languages.map { it.first })
        assertEquals(listOf("ar", "fa"), AppLanguage.languages.map { it.first }.filter(AppLanguage::readsRightToLeft))
        assertEquals("de", AppLanguage.normalize("de"))
        assertEquals("de", AppLanguage.normalize("de-DE"))
        assertEquals("de", AppLanguage.normalize("de-AT"))
        assertEquals("de", AppLanguage.normalize("de-CH"))
        assertEquals("zh-TW", AppLanguage.normalize("zh-TW"))
        assertEquals("zh-TW", AppLanguage.normalize("zh-Hant-TW"))
        assertEquals("zh-TW", AppLanguage.normalize("zh-HK"))
        assertEquals("ko", AppLanguage.normalize("ko"))
        assertEquals("ko", AppLanguage.normalize("ko-KR"))
        assertEquals("ar", AppLanguage.normalize("ar"))
        assertEquals("ar", AppLanguage.normalize("ar-SA"))
        assertEquals("ar", AppLanguage.normalize("ar-EG"))
        assertEquals("fr", AppLanguage.normalize("fr"))
        assertEquals("fr", AppLanguage.normalize("fr-FR"))
        assertEquals("fr", AppLanguage.normalize("fr-CA"))
        assertEquals("fa", AppLanguage.normalize("fa"))
        assertEquals("fa", AppLanguage.normalize("fa-IR"))
        assertEquals("fa", AppLanguage.normalize("fa-AF"))
        assertEquals("zh-CN", AppLanguage.normalize("zh-Hans-CN"))
        assertEquals("ja", AppLanguage.normalize("ja"))
        assertEquals("ja", AppLanguage.normalize("ja-JP"))
        assertEquals("ja", AppLanguage.normalize("ja-JP-u-ca-japanese"))
        assertEquals("es", AppLanguage.normalize("es"))
        assertEquals("es", AppLanguage.normalize("es-ES"))
        assertEquals("es", AppLanguage.normalize("es-MX"))
        assertEquals("tr", AppLanguage.normalize("tr"))
        assertEquals("tr", AppLanguage.normalize("tr-TR"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-BR"))
        assertEquals("pt-BR", AppLanguage.normalize("pt"))
        assertEquals("pt-BR", AppLanguage.normalize("pt-Latn-BR"))
        assertEquals("", AppLanguage.normalize("pt-PT"))
        // Indonesian goes by "in" too on Android and older Java.
        assertEquals("id", AppLanguage.normalize("id"))
        assertEquals("id", AppLanguage.normalize("id-ID"))
        assertEquals("id", AppLanguage.normalize("in"))
        assertEquals("id", AppLanguage.normalize("in-ID"))
    }

    @Test
    fun `every offered language is fully translated`() {
        val (englishStrings, englishPlurals) = texts(File(res, "values/strings.xml"))
        for (tag in offered().filter { it != "en" }) {
            val file = File(res, "${valuesFolder(tag)}/strings.xml")
            assertTrue("$tag is offered but has no ${file.path}", file.isFile)
            val (strings, plurals) = texts(file)
            val missing = englishStrings.keys.filter { strings[it].isNullOrBlank() }
            assertTrue("$tag is offered but misses ${missing.size} strings: ${missing.take(20)}", missing.isEmpty())
            val missingPlurals = englishPlurals.keys - plurals.keys
            assertTrue("$tag is offered but misses plurals: $missingPlurals", missingPlurals.isEmpty())
        }
    }

    private val placeholder = Regex("""%(?:\d+\$)?(?:\.\d+)?[sdf]""")

    private fun placeholders(text: String): Set<String> =
        placeholder.findAll(text.replace("%%", "")).map { it.value }.toSet()

    @Test
    fun `every translation has the placeholders of the English text`() {
        val (englishStrings, englishPlurals) = texts(File(res, "values/strings.xml"))
        val wrong = mutableListOf<String>()
        for (tag in offered().filter { it != "en" }) {
            val (strings, plurals) = texts(File(res, "${valuesFolder(tag)}/strings.xml"))
            for ((name, english) in englishStrings) {
                val text = strings[name] ?: continue
                if (placeholders(text) != placeholders(english)) wrong += "$tag $name"
            }
            for ((name, english) in englishPlurals) {
                val expected = english.values.flatMap { placeholders(it) }.toSet()
                for ((quantity, text) in plurals[name].orEmpty()) {
                    val found = placeholders(text)
                    // "One file" and "two files" may spell the number out, as Arabic does.
                    val spelled = quantity in setOf("zero", "one", "two") && expected.containsAll(found)
                    if (text.isBlank() || (found != expected && !spelled)) wrong += "$tag $name ($quantity)"
                }
            }
        }
        assertEquals(emptyList<String>(), wrong)
    }
}
