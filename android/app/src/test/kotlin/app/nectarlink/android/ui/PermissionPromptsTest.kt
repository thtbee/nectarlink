// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PermissionPromptsTest {
    private val no = mapOf("camera" to false)

    @Test
    fun aNoAndroidGaveByItselfOpensItsSettings() {
        assertTrue(PermissionPrompts.wasNotShown(no, tookMs = 40) { false })
        assertTrue(PermissionPrompts.wasNotShown(mapOf("read" to false, "send" to false), tookMs = 40) { false })
    }

    @Test
    fun aNoFromTheUserIsLeftAtThat() {
        // The first no: Android would ask again. The second, or a prompt swiped away: it was on screen for a while.
        assertFalse(PermissionPrompts.wasNotShown(no, tookMs = 40) { true })
        assertFalse(PermissionPrompts.wasNotShown(no, tookMs = 1_500) { false })
    }

    @Test
    fun aYesOrNoAnswerAtAllOpensNothing() {
        assertFalse(PermissionPrompts.wasNotShown(mapOf("camera" to true), tookMs = 40) { false })
        assertFalse(PermissionPrompts.wasNotShown(mapOf("read" to true, "send" to false), tookMs = 40) { false })
        assertFalse(PermissionPrompts.wasNotShown(emptyMap(), tookMs = 40) { false })
    }

    @Test
    fun whatIsAskedWaitsForTheRootWhateverScreenAsked() {
        PermissionPrompts.ask(arrayOf("a", "b"))
        val waiting = PermissionPrompts.asking.value!!
        assertEquals(listOf("a", "b"), waiting)
        PermissionPrompts.taken(waiting)
        assertNull(PermissionPrompts.asking.value)
        PermissionPrompts.ask(emptyArray())
        assertNull(PermissionPrompts.asking.value)
    }
}
