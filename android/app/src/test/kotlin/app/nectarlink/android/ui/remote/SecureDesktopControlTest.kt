// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.SecureDesktopInputEvent
import app.nectarlink.core.TouchPhase
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SecureDesktopControlTest {
    @Test
    fun mapsAllowedKeysAndShortcutsAndRejectsDisallowedOnes() {
        assertEquals(
            SecureDesktopInputEvent.Key("enter", emptyList()),
            SecureDesktopInputMapper.mapRemoteKey("enter"),
        )
        assertEquals(
            SecureDesktopInputEvent.Key("y", listOf("alt")),
            SecureDesktopInputMapper.mapRemoteKey("y", listOf("alt")),
        )
        assertEquals(
            SecureDesktopInputEvent.Key("c", listOf("ctrl")),
            SecureDesktopInputMapper.mapRemoteKey("copy"),
        )
        assertEquals(
            SecureDesktopInputEvent.Key("v", listOf("ctrl")),
            SecureDesktopInputMapper.mapRemoteKey("paste"),
        )

        // Win key, Win modifiers, lock/task_view shortcuts, Ctrl+Alt+Delete, and duplicate mods are rejected.
        assertNull(SecureDesktopInputMapper.mapRemoteKey("win"))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("l", listOf("win")))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("lock"))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("task_view"))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("delete", listOf("ctrl", "alt")))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("a", listOf("ctrl", "ctrl")))
        assertNull(SecureDesktopInputMapper.mapRemoteKey("a", emptyList()))
    }

    @Test
    fun mapsMirrorTouchScrollTextAndKeys() {
        assertEquals(
            listOf(
                SecureDesktopInputEvent.MoveAbs(0.25f, 0.75f),
                SecureDesktopInputEvent.Button("left", "down"),
            ),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Touch(TouchPhase.DOWN, 0.25f, 0.75f)),
        )
        assertEquals(
            listOf(SecureDesktopInputEvent.MoveAbs(1f, 0f)),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Touch(TouchPhase.MOVE, 1.5f, -0.2f)),
        )
        assertEquals(
            listOf(
                SecureDesktopInputEvent.MoveAbs(0.5f, 0.5f),
                SecureDesktopInputEvent.Button("left", "up"),
            ),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Touch(TouchPhase.UP, 0.5f, 0.5f)),
        )
        assertEquals(
            listOf(
                SecureDesktopInputEvent.MoveAbs(0.4f, 0.6f),
                SecureDesktopInputEvent.Scroll(0f, -2f),
            ),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Scroll(0.4f, 0.6f, 0f, -2f)),
        )
        assertEquals(
            listOf(SecureDesktopInputEvent.Text("hello")),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Text("hello")),
        )
        assertEquals(
            emptyList<SecureDesktopInputEvent>(),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Key("recents")),
        )
        assertEquals(
            listOf(SecureDesktopInputEvent.Key("backspace", emptyList())),
            SecureDesktopInputMapper.mapMirrorInput(MirrorInputEvent.Key("backspace")),
        )
    }

    @Test
    fun hostKeyFingerprintIsGroupedHexAndDiffersPerKey() {
        val a = SecureDesktopInputMapper.formatHostKeyFingerprint(ByteArray(32) { 1 })
        val b = SecureDesktopInputMapper.formatHostKeyFingerprint(ByteArray(32) { 2 })
        assertEquals(19, a.length)
        assertEquals(4, a.split(' ').size)
        assertNotEquals(a, b)
    }
}
