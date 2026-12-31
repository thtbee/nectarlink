// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.unit.dp
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.ui.Link
import app.nectarlink.android.ui.SOURCE_ADDRESS
import app.nectarlink.android.ui.licenses.Notice
import app.nectarlink.android.ui.licenses.NoticePart
import app.nectarlink.android.ui.licenses.Notices
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** Settings › Help and about › Licenses, with the list this build really packs. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class LicensesPageTest {

    @get:Rule
    val compose = createComposeRule()

    private val assets = RuntimeEnvironment.getApplication().assets

    private fun waitForList() = compose.waitUntil(10_000) { compose.onAllNodesWithTag("licenses-list").fetchSemanticsNodes().isNotEmpty() }

    @Test
    fun everythingTheAppIsMadeWithHasItsLicense() {
        val notices = Notices.load(assets)
        fun texts(name: String): String {
            val notice = notices.entries.firstOrNull { it.name == name } ?: error("$name isn't listed")
            return Notices.texts(assets, notice).joinToString("\n")
        }
        assertTrue("GNU GENERAL PUBLIC LICENSE" in texts("NectarLink"))
        assertTrue("Additional permission under GNU GPL version 3, section 7" in texts("NectarLink"))
        assertTrue("Mozilla Public License Version 2.0" in texts("NectarLink core"))
        assertTrue("SIL OPEN FONT LICENSE" in texts("Figtree"))
        assertTrue("SIL OPEN FONT LICENSE" in texts("Vazirmatn"))
        assertTrue("GNU LESSER GENERAL PUBLIC LICENSE" in texts("com.github.MuntashirAkon.spake2-java:spake2-android"))
        assertTrue("Apache License" in texts("org.jetbrains.kotlin:kotlin-stdlib"))
        assertTrue("Permission is hereby granted" in texts("iroh"))
        NoticePart.entries.forEach { assertTrue(it.name, notices.of(it).isNotEmpty()) }
        notices.entries.forEach { notice ->
            assertTrue(notice.name, notice.license.isNotEmpty() && notice.texts.isNotEmpty())
        }
        // Each opens a page of its own, and Android can bring it back.
        val pages = notices.entries.map { SettingsPage.License(it.name, it.version) }
        assertEquals(pages.size, pages.toSet().size)
        pages.forEach { assertEquals(it, SettingsPage.parse(it.token)) }
    }

    @Test
    fun theListSaysWhereTheSourceIsAndOpensALicense() {
        val opened = mutableListOf<Notice>()
        compose.setContent { MaterialTheme { LicensesPage(24.dp, onBack = {}) { opened += it } } }
        waitForList()
        val list = compose.onNodeWithTag("licenses-list")
        list.performScrollToNode(hasText(SOURCE_ADDRESS))
        val source = compose.onNodeWithTag(rowTag("licenses.source"))
        // Google Play's build says it, and links nothing.
        if (BuildConfig.PLAY) source.assertHasNoClickAction() else source.assertHasClickAction()
        if (!BuildConfig.PLAY) assertEquals("https://$SOURCE_ADDRESS", Link.REPO.url)
        list.performScrollToNode(hasTestTag("license:net.java.dev.jna:jna"))
        compose.onNodeWithTag("license:net.java.dev.jna:jna").performClick()
        assertEquals(listOf("net.java.dev.jna:jna"), opened.map { it.name })
    }

    @Test
    fun theLongestLicenseIsInPiecesAndReadsToItsEnd() {
        val app = Notices.load(assets).of(NoticePart.APP).first()
        compose.setContent { MaterialTheme { LicensePage(SettingsPage.License(app.name, app.version), 24.dp, onBack = {}) } }
        waitForList()
        val end = hasText("This permission only relaxes the restrictions described above", substring = true)
        compose.onNodeWithTag("licenses-list").performScrollToNode(end)
        compose.onNode(end).assertIsDisplayed()
    }
}
