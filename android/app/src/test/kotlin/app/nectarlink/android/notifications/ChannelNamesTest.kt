// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class ChannelNamesTest {
    private val sources = listOf(File("src/main/kotlin"), File("app/src/main/kotlin"), File("android/app/src/main/kotlin")).first { it.isDirectory }

    /** A channel missing here would keep its old name after a change of language. */
    @Test
    fun everyChannelTheAppMakesHasItsNameHere() {
        val declared = Regex("const val \\w*CHANNEL\\w* = \"(\\w+)\"")
        val made = sources.walkTopDown().filter { it.extension == "kt" }
            .flatMap { file -> declared.findAll(file.readText()).filterNot { "OLD_CHANNEL" in it.value }.map { it.groupValues[1] } }
            .toSortedSet()
        assertEquals(made, ChannelNames.names.keys.toSortedSet())
    }
}
