// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import android.app.Application
import androidx.activity.BackEventCompat
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Pages A, B over A, and C over B, with a finger on its way back. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class BackContentTest {

    @get:Rule
    val compose = createComposeRule()

    private var top by mutableStateOf("A")
    private var word by mutableStateOf("one")
    private var backs = 0

    /** Pages that aren't kept under another, and what was tapped. */
    private val lettingGo = mutableSetOf<String>()
    private val taps = mutableListOf<String>()

    /** What Back does: a step back, unless a test says otherwise. */
    private var onBack: () -> Unit = { top = order[order.indexOf(top) - 1] }
    private val order = listOf("A", "B", "C")
    private val made = mutableListOf<String>()
    private val gone = mutableListOf<String>()
    private val lifecycles = mutableMapOf<String, Lifecycle>()
    private val innerBacks = mutableListOf<String>()
    private lateinit var dispatcher: OnBackPressedDispatcher

    @Before
    fun show() {
        compose.setContent {
            dispatcher = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            val said = word
            MaterialTheme {
                BackContent(
                    target = top,
                    below = order.getOrNull(order.indexOf(top) - 1),
                    onBack = {
                        backs++
                        onBack()
                    },
                    contentKey = { it },
                    move = { _, _ -> PageMove(from = { it / 10 }, to = { -it / 10 }) },
                    covered = { if (it in lettingGo) Covered.GONE else Covered.KEPT },
                ) { page ->
                    DisposableEffect(Unit) {
                        made += page
                        onDispose { gone += page }
                    }
                    lifecycles[page] = LocalLifecycleOwner.current.lifecycle
                    if (page == "A") BackHandler { innerBacks += page }
                    // In the middle: the page below starts off beside its place.
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        BasicText("$page $said", Modifier.clickable { taps += page })
                    }
                }
            }
        }
        open("B")
    }

    private fun open(page: String) {
        top = page
        compose.waitForIdle()
    }

    private fun event(progress: Float) = BackEventCompat(500f, 900f, progress, BackEventCompat.EDGE_LEFT)

    private fun hold(progress: Float) {
        compose.runOnIdle {
            dispatcher.dispatchOnBackStarted(event(0f))
            dispatcher.dispatchOnBackProgressed(event(progress))
        }
        compose.waitForIdle()
    }

    /** Not there, or made and not on show. */
    private fun assertUnseen(text: String) {
        val there = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
        if (there) compose.onNodeWithText(text).assertIsNotDisplayed()
    }

    private fun state(page: String) = lifecycles.getValue(page).currentState

    @Test
    fun theCoveredPageStaysMadeAsleepAndUnseen() {
        assertEquals(listOf("A", "B"), made)
        assertTrue(gone.isEmpty())
        assertEquals(Lifecycle.State.CREATED, state("A"))
        assertEquals(Lifecycle.State.RESUMED, state("B"))
        assertUnseen("A one")
        compose.onNodeWithText("B one").assertIsDisplayed()
        // What goes on meanwhile isn't its business, and Back isn't its either.
        word = "two"
        compose.waitForIdle()
        compose.runOnIdle { dispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), innerBacks)
        assertEquals("A", top)
        compose.onNodeWithText("A two").assertIsDisplayed()
        assertEquals("A wasn't made again", listOf("A", "B"), made)
    }

    @Test
    fun aHeldSwipeShowsBothPagesAndWakesNothing() {
        hold(0.6f)
        compose.onNodeWithText("A one").assertIsDisplayed()
        compose.onNodeWithText("B one").assertIsDisplayed()
        assertEquals(Lifecycle.State.CREATED, state("A"))
        assertEquals(0, backs)
    }

    @Test
    fun lettingGoGoesBackOnceAndTheOtherPageIsGone() {
        hold(0.6f)
        compose.runOnIdle { dispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals(1, backs)
        assertEquals("A", top)
        compose.onNodeWithText("A one").assertIsDisplayed()
        assertUnseen("B one")
        assertEquals(listOf("B"), gone)
        assertEquals(Lifecycle.State.RESUMED, state("A"))
    }

    @Test
    fun aChangeOfMindGoesNowhere() {
        hold(0.8f)
        compose.runOnIdle { dispatcher.dispatchOnBackCancelled() }
        compose.waitForIdle()
        assertEquals(0, backs)
        assertEquals("B", top)
        assertUnseen("A one")
        compose.onNodeWithText("B one").assertIsDisplayed()
        assertEquals(listOf("A", "B"), made)
        assertEquals(Lifecycle.State.RESUMED, state("B"))
    }

    @Test
    fun anotherSwipeRightAfterAChangeOfMindIsItsOwn() {
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread {
            dispatcher.dispatchOnBackStarted(event(0f))
            dispatcher.dispatchOnBackProgressed(event(0.8f))
        }
        compose.mainClock.advanceTimeBy(64)
        compose.runOnUiThread { dispatcher.dispatchOnBackCancelled() }
        // Halfway back to its place.
        compose.mainClock.advanceTimeBy(80)
        compose.runOnUiThread {
            dispatcher.dispatchOnBackStarted(event(0f))
            dispatcher.dispatchOnBackProgressed(event(0.5f))
        }
        // Longer than the first one's way back takes: it doesn't end the second.
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithText("A one").assertIsDisplayed()
        compose.runOnUiThread { dispatcher.onBackPressed() }
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertEquals(1, backs)
        compose.onNodeWithText("A one").assertIsDisplayed()
        assertUnseen("B one")
    }

    @Test
    fun aSwipeWhileThePageStillOpensDoesNotWaitForIt() {
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { top = "C" }
        // Compose hears of it here; the clock alone doesn't tell it.
        compose.waitForIdle()
        compose.mainClock.advanceTimeBy(100)
        assertEquals("C is on its way", listOf("A", "B", "C"), made)
        compose.runOnUiThread {
            dispatcher.dispatchOnBackStarted(event(0f))
            dispatcher.dispatchOnBackProgressed(event(0.5f))
        }
        compose.mainClock.advanceTimeBy(48)
        compose.onNodeWithText("B one").assertIsDisplayed()
        compose.onNodeWithText("C one").assertIsDisplayed()
        compose.runOnUiThread { dispatcher.onBackPressed() }
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertEquals("B", top)
        assertEquals("B wasn't made again", listOf("A", "B", "C"), made)
        assertEquals(listOf("C"), gone)
    }

    @Test
    fun twoStepsBackFindBothPagesThere() {
        open("C")
        repeat(2) {
            hold(0.4f)
            compose.runOnIdle { dispatcher.onBackPressed() }
            compose.waitForIdle()
        }
        assertEquals("A", top)
        assertEquals(listOf("A", "B", "C"), made)
        assertEquals(listOf("C", "B"), gone)
    }

    @Test
    fun aSwipeThatAnotherPageOpensOverClosesNothing() {
        hold(0.5f)
        open("C")
        compose.runOnIdle { dispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals(0, backs)
        assertEquals("C", top)
        compose.onNodeWithText("C one").assertIsDisplayed()
        assertUnseen("B one")
        // The next one is C's.
        compose.runOnIdle { dispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals("B", top)
    }

    @Test
    fun backAgainBeforeThePageRunsIsForThatPage() {
        hold(0.6f)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { dispatcher.onBackPressed() }
        compose.mainClock.advanceTimeBy(160)
        assertEquals("A", top)
        assertEquals("still on its way", Lifecycle.State.CREATED, state("A"))
        compose.runOnUiThread { dispatcher.onBackPressed() }
        compose.mainClock.advanceTimeBy(100)
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertEquals(listOf("A"), innerBacks)
        assertEquals(1, backs)
    }

    @Test
    fun onlyThePageOnShowIsTapped() {
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread {
            dispatcher.dispatchOnBackStarted(event(0f))
            dispatcher.dispatchOnBackProgressed(event(0.5f))
        }
        compose.mainClock.advanceTimeBy(48)
        compose.onNodeWithText("B one").performClick()
        compose.mainClock.advanceTimeBy(48)
        assertEquals("not under a finger", emptyList<String>(), taps)
        compose.runOnUiThread { dispatcher.onBackPressed() }
        // B is faded out, A not yet in its place.
        compose.mainClock.advanceTimeBy(200)
        assertUnseen("B one")
        compose.onNodeWithText("A one").performClick()
        compose.mainClock.advanceTimeBy(48)
        assertEquals(listOf("A"), taps)
    }

    @Test
    fun aPageThatLetsGoIsMadeAgainWithoutBeingShownBefore() {
        lettingGo += "B"
        open("C")
        assertEquals(listOf("B"), gone)
        hold(0.5f)
        compose.onNodeWithText("C one").assertIsDisplayed()
        assertUnseen("B one")
        compose.runOnIdle { dispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals("B", top)
        compose.onNodeWithText("B one").assertIsDisplayed()
        assertEquals(listOf("A", "B", "C", "B"), made)
    }

    @Test
    fun aBackThatLeadsNowhereBringsThePageBack() {
        onBack = {}
        hold(0.7f)
        compose.runOnIdle { dispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals(1, backs)
        compose.onNodeWithText("B one").assertIsDisplayed()
        assertUnseen("A one")
    }

    @Test
    fun aPageOpenedByALinkGetsTheOneBelowReadyALittleLater() {
        // From nothing: the first page on show is B itself.
        assertFalse(gone.contains("A"))
        open("C")
        open("A")
        open("C")
        // B is below C, and wasn't there: it comes once C is still.
        compose.mainClock.advanceTimeBy(2_000)
        compose.waitForIdle()
        assertTrue(made.count { it == "B" } == 2)
        assertUnseen("B one")
    }
}
