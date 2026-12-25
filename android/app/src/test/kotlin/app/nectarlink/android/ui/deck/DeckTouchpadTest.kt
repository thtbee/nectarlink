// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.deck

import android.app.Application
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core.RemoteAccess
import app.nectarlink.android.ui.remote.POINTER_STEP
import app.nectarlink.android.ui.remote.touchpadActions
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.core.DeckTile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** The touchpad a Deck tile opens over Deck (#1704): what it shows, how it closes, and TalkBack's way to use it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w411dp-h891dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class DeckTouchpadTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val close = app.getString(R.string.deck_touchpad_close)

    private var visible by mutableStateOf(true)
    private var state by mutableStateOf(DeckTouchpadState.Ready)
    private val pressed = mutableListOf<String>()
    private var tilesPressed = 0
    private var backs: OnBackPressedDispatcher? = null

    private fun show(fontScale: Float = 1f) {
        compose.setContent {
            backs = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
            CompositionLocalProvider(
                LocalReducedMotion provides true,
                LocalDensity provides Density(1f, fontScale),
            ) {
                MaterialTheme {
                    Box(Modifier.fillMaxSize()) {
                        Box(Modifier.fillMaxSize().clickable { tilesPressed++ })
                        DeckTouchpadPanel(
                            visible = visible,
                            pcName = "Desk",
                            online = state != DeckTouchpadState.Offline,
                            state = state,
                            onButton = { pressed += it },
                            onClose = { visible = false },
                            offline = { Text("away") },
                            pad = { modifier -> Box(modifier.testTag("pad")) },
                        )
                    }
                }
            }
        }
    }

    @Test
    fun `only the touchpad tile opens it`() {
        assertTrue(opensTouchpad(DeckTile("t", "Touchpad", "touchpad", "blue", "touchpad", image = null)))
        assertFalse(opensTouchpad(DeckTile("t", "Touchpad", "touchpad", "blue", "lock_pc", image = null)))
    }

    @Test
    fun `it says why the PC would not follow it`() {
        assertEquals(DeckTouchpadState.Ready, deckTouchpadState(online = true, RemoteAccess.Allowed))
        assertEquals(DeckTouchpadState.Denied, deckTouchpadState(online = true, RemoteAccess.Denied))
        assertEquals(DeckTouchpadState.Unsupported, deckTouchpadState(online = true, RemoteAccess.Unsupported))
        assertEquals(DeckTouchpadState.Offline, deckTouchpadState(online = false, RemoteAccess.Allowed))
        assertEquals(DeckTouchpadState.Offline, deckTouchpadState(online = false, RemoteAccess.Denied))
        assertEquals("one lost command isn't a lost PC", DeckTouchpadState.Ready, deckTouchpadState(true, RemoteAccess.Offline))
    }

    @Test
    fun `a PC that takes the permission away is asked for the reason`() {
        // A press finds control no longer offered, as with an old PC; asking tells the two apart.
        assertTrue(isBlocked(RemoteAccess.Unsupported) && isBlocked(RemoteAccess.Denied))
        assertFalse(isBlocked(RemoteAccess.Allowed) || isBlocked(RemoteAccess.Offline))
        assertEquals(RemoteAccess.Denied, accessAfter(RemoteAccess.Unsupported, RemoteAccess.Denied, opened = false))
        assertEquals("allowed again", RemoteAccess.Allowed, accessAfter(RemoteAccess.Denied, RemoteAccess.Allowed, opened = false))
        assertEquals("only its tiles", RemoteAccess.Unsupported, accessAfter(RemoteAccess.Unsupported, RemoteAccess.Allowed, opened = false))
        assertEquals("a new try", RemoteAccess.Allowed, accessAfter(RemoteAccess.Unsupported, RemoteAccess.Allowed, opened = true))
    }

    @Test
    fun `it fits a phone both ways, a tablet, a small window and large text`() {
        val rooms = listOf(
            DpSize(387.dp, 800.dp), // a phone
            DpSize(800.dp, 340.dp), // the same, sideways
            DpSize(1200.dp, 760.dp), // a tablet
            DpSize(760.dp, 1200.dp),
            DpSize(300.dp, 260.dp), // a small window
        )
        for (room in rooms) for (scale in listOf(1f, 1.3f, 2f)) {
            val size = deckTouchpadSize(room, scale)
            assertTrue("$room at $scale: $size", size.width <= room.width && size.height <= room.height)
            assertTrue("$room at $scale: $size", size.width >= minOf(room.width, 300.dp) * 0.9f)
            assertTrue("$room at $scale: $size", size.height >= minOf(room.height, 340.dp))
        }
        val phone = DpSize(387.dp, 800.dp)
        assertTrue("Deck stays in sight above it", deckTouchpadSize(phone, 1f).height < phone.height * 0.7f)
        assertTrue(deckTouchpadSize(phone, 1.5f).height >= deckTouchpadSize(phone, 1f).height)
        assertEquals("small on a tablet", DpSize(640.dp, 440.dp), deckTouchpadSize(DpSize(1200.dp, 760.dp), 1f))
    }

    @Test
    fun `it has the pad and the mouse's buttons, and the X leads back to Deck`() {
        show()
        compose.onNodeWithTag("pad").assertIsDisplayed()
        for (label in listOf(R.string.remote_left_click, R.string.remote_middle_click, R.string.remote_right_click)) {
            compose.onNodeWithText(app.getString(label)).assertIsDisplayed().performClick()
        }
        assertEquals(listOf("left", "middle", "right"), pressed)
        compose.onNodeWithContentDescription(close).performClick()
        compose.waitForIdle()
        assertFalse(visible)
        compose.onNodeWithTag("pad").assertDoesNotExist()
    }

    @Test
    fun `everything is there with the largest text`() {
        show(fontScale = 2f)
        compose.onNodeWithTag("pad").assertIsDisplayed()
        compose.onNodeWithContentDescription(close).assertIsDisplayed()
        compose.onNodeWithText(app.getString(R.string.remote_right_click)).assertIsDisplayed()
    }

    @Test
    fun `back closes it, and a tap beside it does nothing`() {
        show()
        compose.onRoot().performTouchInput { click(Offset(200f, 40f)) }
        compose.waitForIdle()
        assertTrue("still open", visible)
        assertEquals("no tile behind it was pressed", 0, tilesPressed)
        compose.runOnIdle { backs!!.onBackPressed() }
        compose.waitForIdle()
        assertFalse(visible)
        // Once it's gone, the tiles take taps again.
        compose.onRoot().performTouchInput { click(Offset(200f, 40f)) }
        compose.waitForIdle()
        assertEquals(1, tilesPressed)
    }

    @Test
    fun `not allowed, too old or away, it says so in place of the pad and can be closed`() {
        show()
        for ((next, text) in listOf(
            DeckTouchpadState.Denied to app.getString(R.string.remote_denied_text, "Desk"),
            DeckTouchpadState.Unsupported to app.getString(R.string.remote_unsupported_text, "Desk"),
            DeckTouchpadState.Offline to "away",
        )) {
            state = next
            compose.waitForIdle()
            compose.onNodeWithText(text).assertIsDisplayed()
            compose.onNodeWithTag("pad").assertDoesNotExist()
            compose.onNodeWithText(app.getString(R.string.remote_left_click)).assertDoesNotExist()
            compose.onNodeWithContentDescription(close).assertIsDisplayed()
        }
        // Back, or allowed on the PC meanwhile: the pad is there again.
        state = DeckTouchpadState.Ready
        compose.waitForIdle()
        compose.onNodeWithTag("pad").assertIsDisplayed()
    }

    @Test
    fun `TalkBack clicks, right-clicks and moves the pointer`() {
        val moves = mutableListOf<Offset>()
        compose.setContent {
            MaterialTheme {
                Box(touchpadActions(onButton = { pressed += it }, onMove = { x, y -> moves += Offset(x, y) }).size(200.dp))
            }
        }
        val pad = compose.onNodeWithContentDescription(app.getString(R.string.remote_mode_touchpad))
        pad.performSemanticsAction(SemanticsActions.OnClick)
        pad.performSemanticsAction(SemanticsActions.OnLongClick)
        assertEquals(listOf("left", "right"), pressed)

        val actions = pad.fetchSemanticsNode().config[SemanticsActions.CustomActions]
        assertEquals(
            listOf(R.string.remote_pointer_left, R.string.remote_pointer_right, R.string.remote_pointer_up, R.string.remote_pointer_down)
                .map { app.getString(it) },
            actions.map { it.label },
        )
        compose.runOnIdle { actions.forEach { assertTrue(it.action()) } }
        assertEquals(
            listOf(Offset(-POINTER_STEP, 0f), Offset(POINTER_STEP, 0f), Offset(0f, -POINTER_STEP), Offset(0f, POINTER_STEP)),
            moves,
        )
    }
}
