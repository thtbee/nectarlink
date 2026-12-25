// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import app.nectarlink.android.R
import app.nectarlink.android.core.StoreCapabilities
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/** Settings' English text, read from values/strings.xml, for tests that search it. */
internal object English {
    private val mainDir: File = listOf(File("src/main"), File("app/src/main"), File("android/app/src/main"))
        .firstOrNull { it.isDirectory }
        ?: error("Could not locate src/main from ${File(".").absolutePath}")

    private val texts: Map<String, String> by lazy {
        val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder()
            .parse(File(mainDir, "res/values/strings.xml"))
        val nodes = doc.getElementsByTagName("string")
        (0 until nodes.length).associate { i ->
            val node = nodes.item(i) as org.w3c.dom.Element
            node.getAttribute("name") to node.textContent.replace("\\'", "'").replace("\\\"", "\"")
        }
    }

    private val names: Map<Int, String> by lazy {
        R.string::class.java.fields.associate { it.getInt(null) to it.name }
    }

    fun label(id: Int): String {
        val name = names[id] ?: error("no string resource $id")
        return texts[name] ?: error("$name isn't in values/strings.xml")
    }
}

/** The GitHub build on a phone that offers everything. */
internal val GITHUB = RowContext(
    play = false,
    backup = StoreCapabilities.backup("github"),
    bankingPause = true,
    updates = true,
    allFilesOffered = true,
    languagePicker = true,
    unlockSupported = true,
    elevatedSetupShown = true,
    privacyPage = false,
    otherServices = true,
    stylus = true,
    rightToLeft = true,
)

/** The Google Play build: no updates, no All files access, the privacy page linked. */
internal val PLAY = GITHUB.copy(play = true, backup = StoreCapabilities.backup("play"), updates = false, allFilesOffered = false, privacyPage = true, otherServices = false)

/** F-Droid updates the app and has no history backup. */
internal val FDROID = GITHUB.copy(updates = false, backup = StoreCapabilities.backup("fdroid"))

internal val STUDIO = SettingsDevice("studio", "Studio PC", isPc = true, online = true)
internal val TABLET = SettingsDevice("tab", "Pixel Tablet", isPc = false, online = false)
internal val BOTH = listOf(STUDIO, TABLET)
