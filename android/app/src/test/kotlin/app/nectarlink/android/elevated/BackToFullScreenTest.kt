// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** An app a phone mod shrinks into a small window fills its display again, once per start (#1624). */
class BackToFullScreenTest {
    private val asked = ArrayList<Any>()
    private var works = true
    private val window = BackToFullScreen { task ->
        asked += task
        works
    }

    private fun shown(task: String, mode: Int) = BackToFullScreen.Shown(task, mode)

    @Test
    fun aFullScreenAppIsLeftAlone() {
        repeat(3) { assertFalse(window.check(listOf(shown("app", 1), shown("other", 0)))) }
        assertFalse(window.check(emptyList()))
        assertEquals(emptyList<Any>(), asked)
    }

    @Test
    fun aShrunkAppIsPutBackOnce() {
        assertFalse("not shrunk yet", window.check(listOf(shown("app", 1))))
        assertTrue(window.check(listOf(shown("below", 1), shown("app", 5))))
        // Shrunk again: left as it is, so the mod and NectarLink don't take turns.
        repeat(5) { assertFalse(window.check(listOf(shown("app", 5)))) }
        assertEquals(listOf<Any>("app"), asked)
    }

    @Test
    fun oneThatDidNotWorkIsNotTriedAgain() {
        works = false
        assertFalse(window.check(listOf(shown("app", 5))))
        works = true
        assertFalse(window.check(listOf(shown("app", 5))))
        assertEquals(1, asked.size)
    }

    @Test
    fun smallWindowsAreFreeformAndPhoneMakersOwnButNotPictureInPicture() {
        assertTrue(BackToFullScreen.isSmallWindow(5))
        assertTrue(BackToFullScreen.isSmallWindow(6))
        assertTrue(BackToFullScreen.isSmallWindow(100))
        assertFalse(BackToFullScreen.isSmallWindow(0))
        assertFalse(BackToFullScreen.isSmallWindow(1))
        assertFalse(BackToFullScreen.isSmallWindow(2))
    }

    @Test
    fun aTaskThatCannotBeReadCountsAsFullScreen() {
        assertFalse(BackToFullScreen.isSmallWindow(BackToFullScreen.windowingMode("not a task")))
    }
}
