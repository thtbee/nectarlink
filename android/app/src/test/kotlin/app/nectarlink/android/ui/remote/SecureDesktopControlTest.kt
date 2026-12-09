// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.SecureDesktopInputEvent
import app.nectarlink.core.TouchPhase
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SecureDesktopControlTest {
    @Test
    fun onlyTheKeysAConsentPromptNeedsGoThrough() {
        for (key in listOf("tab", "enter", "escape", "space", "left", "right", "up", "down")) {
            assertEquals(SecureDesktopInputEvent.Key(key), SecureDesktopInputMapper.mapRemoteKey(key))
        }
        // No modifiers, letters, Win, shortcuts or Ctrl+Alt+Delete.
        assertNull(SecureDesktopInputMapper.mapRemoteKey("enter", listOf("alt")))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("y", listOf("alt")))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("y"))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("win"))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("lock"))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("copy"))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("delete", listOf("ctrl", "alt")))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("f4"))
    }

    @Test
    fun aTapIsOneClickAtWhereTheFingerWentDown() {
        val touch = SecureDesktopTouchMapper()
        assertEquals(emptyList<SecureDesktopInputEvent>(), touch.map(TouchPhase.DOWN, 0.25f, 0.75f))
        // A wobble smaller than the slop is still a tap.
        assertEquals(emptyList<SecureDesktopInputEvent>(), touch.map(TouchPhase.MOVE, 0.252f, 0.751f))
        assertEquals(
            listOf(SecureDesktopInputEvent.MoveAbs(0.25f, 0.75f), SecureDesktopInputEvent.Button("left", "click")),
            touch.map(TouchPhase.UP, 0.253f, 0.752f),
        )
    }

    @Test
    fun aDragIsDownMovesAndUp() {
        val touch = SecureDesktopTouchMapper()
        touch.map(TouchPhase.DOWN, 0.1f, 0.1f)
        assertEquals(
            listOf(
                SecureDesktopInputEvent.MoveAbs(0.1f, 0.1f),
                SecureDesktopInputEvent.Button("left", "down"),
                SecureDesktopInputEvent.MoveAbs(0.3f, 0.1f),
            ),
            touch.map(TouchPhase.MOVE, 0.3f, 0.1f),
        )
        assertEquals(listOf(SecureDesktopInputEvent.MoveAbs(1f, 0f)), touch.map(TouchPhase.MOVE, 1.5f, -0.2f))
        assertEquals(
            listOf(SecureDesktopInputEvent.MoveAbs(0.5f, 0.5f), SecureDesktopInputEvent.Button("left", "up")),
            touch.map(TouchPhase.UP, 0.5f, 0.5f),
        )
        // An up with no down (the session started mid-touch) sends nothing.
        assertEquals(emptyList<SecureDesktopInputEvent>(), touch.map(TouchPhase.UP, 0.5f, 0.5f))
    }

    @Test
    fun screenViewInputDropsTextAndKeepsScroll() {
        val touch = SecureDesktopTouchMapper()
        assertEquals(
            listOf(SecureDesktopInputEvent.MoveAbs(0.4f, 0.6f), SecureDesktopInputEvent.Scroll(0f, -2f)),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Scroll(0.4f, 0.6f, 0f, -2f), touch),
        )
        assertTrue(SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Text("hunter2"), touch).isEmpty())
        assertTrue(SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Key("backspace"), touch).isEmpty())
        assertEquals(
            listOf(SecureDesktopInputEvent.Key("enter")),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Key("enter"), touch),
        )
    }

    @Test
    fun theCodeReadsInTwoGroups() {
        assertEquals("482 913", SecureDesktopInputMapper.formatCode("482913"))
        assertEquals("12345", SecureDesktopInputMapper.formatCode("12345"))
    }
}
