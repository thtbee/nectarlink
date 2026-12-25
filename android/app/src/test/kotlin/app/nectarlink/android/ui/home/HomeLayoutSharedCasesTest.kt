// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import java.io.File
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Runs the Home layout cases shared with the desktop (`docs/design/home-layout-cases.json`)
 * that Android's rules can take as they are: the wide-band order and how a saved column folds
 * when fewer columns show.
 *
 * The other sections don't apply here: Android counts columns by dp breakpoints rather than a
 * minimum column width, places cards with its own measurements, and its ops and loading work
 * on the app's own card catalogue rather than the made-up one in the file.
 */
class HomeLayoutSharedCasesTest {

    private val cases: JSONObject by lazy { JSONObject(sharedCasesFile().readText()) }

    @Test
    fun normalizeMatchesTheSharedReadingOrder() {
        val normalize = cases.getJSONArray("normalize")
        assertTrue("the shared file has normalize cases", normalize.length() > 0)
        for (i in 0 until normalize.length()) {
            val case = normalize.getJSONObject(i)
            val name = case.getString("name")
            val cards = case.getJSONArray("cards").strings().map(::parseCard)
            val byId = cards.associateBy { it.id }
            // Android keeps a hidden card where it was while the desktop lets top wide cards
            // pass it, so the two agree on what shows and in which order, which is what the
            // cases pin down for both.
            val expected = case.getJSONArray("expect").strings()
                .filter { id -> byId[id]?.hidden == false }
            val actual = HomeLayoutRules.normalize(cards)
                .filter { !it.hidden }
                .map { it.id }
            assertEquals(name, expected, actual)
        }
    }

    @Test
    fun effectiveLaneMatchesTheSharedCases() {
        val lanes = cases.getJSONArray("effectiveLane")
        assertTrue("the shared file has effectiveLane cases", lanes.length() > 0)
        for (i in 0 until lanes.length()) {
            val case = lanes.getJSONObject(i)
            val lane = case.getInt("lane")
            val shown = case.getInt("lanes")
            assertEquals(
                "lane $lane with $shown shown",
                case.getInt("expect"),
                HomeLayoutRules.effectiveLane(lane, shown),
            )
        }
    }

    /** Reads a card written `id lane size [wide] [hidden] [autoHide] [new]`. */
    private fun parseCard(text: String): HomeCardEntry {
        val parts = text.trim().split(Regex("\\s+"))
        assertTrue("card '$text' has an id, a lane and a size", parts.size >= 3)
        val flags = parts.drop(3).toSet()
        val size = CardSize.fromWire(parts[2])
        assertNotNull("card '$text' has a known size", size)
        return HomeCardEntry(
            id = parts[0],
            lane = parts[1].toInt(),
            size = size!!,
            wide = "wide" in flags,
            hidden = "hidden" in flags,
            autoHide = "autoHide" in flags,
        )
    }

    private fun JSONArray.strings(): List<String> = List(length()) { getString(it) }

    /** Unit tests run from the module folder; the file lives at the repository root. */
    private fun sharedCasesFile(): File {
        var dir: File? = File(System.getProperty("user.dir") ?: ".").absoluteFile
        while (dir != null) {
            val candidate = File(dir, "docs/design/home-layout-cases.json")
            if (candidate.isFile) return candidate
            dir = dir.parentFile
        }
        val start = System.getProperty("user.dir")
        throw AssertionError("docs/design/home-layout-cases.json not found above $start")
    }
}
