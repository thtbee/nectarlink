// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** How the helper hands every app of the main user to the app, for a PC's System apps (#762). */
class AllAppsLineTest {
    @Test
    fun eachAppCrossesAsOneLineWithItsMarks() {
        val bloat = InputServer.ListedApp(
            pkg = "com.example.bloat",
            label = "Bloat\tware\n",
            system = true,
            removed = true,
            off = false,
            noLauncher = true,
        )
        val line = InputServer.allAppLine(bloat)
        assertEquals("com.example.bloat\tsrn\tBloat ware", line)
        assertEquals(
            Elevated.AllApp("com.example.bloat", "Bloat ware", system = true, removed = true, off = false, noLauncher = true),
            Elevated.parseAllAppLine(line),
        )

        val plain = InputServer.ListedApp("com.example.chat", "", system = false, removed = false, off = false, noLauncher = false)
        assertEquals("com.example.chat\t-\t", InputServer.allAppLine(plain))
        assertEquals(
            Elevated.AllApp("com.example.chat", "", system = false, removed = false, off = false, noLauncher = false),
            Elevated.parseAllAppLine(InputServer.allAppLine(plain)),
        )
        val off = Elevated.parseAllAppLine("com.example.radio\to\tRadio")!!
        assertEquals(true, off.off)
        assertEquals(false, off.removed)
    }

    @Test
    fun anythingElseIsLeftOut() {
        for (bad in listOf("", "com.example.chat", "not a package\t-\tX", "com.example.chat\tx\tChat", "com.example.chat;reboot\t-\tX")) {
            assertNull(bad, Elevated.parseAllAppLine(bad))
        }
    }

    @Test
    fun pmListsPackagesOneALine() {
        assertEquals(
            setOf("com.example.chat", "com.android.chrome"),
            InputServer.parsePmPackages("package:com.example.chat\r\npackage:com.android.chrome\nWarning: something\npackage:bad name\n"),
        )
    }
}
