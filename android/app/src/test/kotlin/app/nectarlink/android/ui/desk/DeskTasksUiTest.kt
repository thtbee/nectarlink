// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.app.Application
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.click
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.tasks.DeskTask
import app.nectarlink.android.tasks.DeskTaskStore
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.android.ui.theme.Tokens
import java.io.File
import java.time.LocalDateTime
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** The to-do list on the Desk clock (#1470): who gets a tap, what fits, and its sheet. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w411dp-h891dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class DeskTasksUiTest {
    @get:Rule(order = 0)
    val folder = TemporaryFolder()

    @get:Rule(order = 1)
    val compose = createComposeRule()

    private val store by lazy { DeskTaskStore(File(folder.root, "tasks.json"), writer = { it.run() }) }
    private val opened = mutableListOf<String?>()
    private var clockTaps = 0

    private fun string(id: Int, vararg args: Any) = RuntimeEnvironment.getApplication().getString(id, *args)

    private fun plural(id: Int, n: Int) = RuntimeEnvironment.getApplication().resources.getQuantityString(id, n, n)

    private fun show(
        graphite: Boolean = false,
        fontScale: Float = 1f,
        direction: LayoutDirection = LayoutDirection.Ltr,
        content: @Composable () -> Unit,
    ) = compose.setContent {
        NectarlinkTheme(appearance = Appearance(mode = "dark", theme = if (graphite) "graphite" else "bloom")) {
            CompositionLocalProvider(
                LocalDeskLook provides DeskLook(graphite, LocalAppFonts.current, Tokens.warningDark),
                LocalDensity provides Density(LocalDensity.current.density, fontScale),
                LocalLayoutDirection provides direction,
                LocalReducedMotion provides true,
                content = content,
            )
        }
    }

    /** The list as on the clock: over a page that takes the taps the list lets through. */
    @Composable
    private fun Resting(width: Int = 360, height: Int = 300, night: Boolean = false, media: Boolean = false, enabled: Boolean = true) {
        val tasks by store.tasks.collectAsState()
        Box(Modifier.requiredSize(width.dp, height.dp).clickable { clockTaps++ }) {
            DeskTaskLines(
                tasks = tasks,
                minute = NOON,
                night = night,
                media = media,
                landscape = false,
                enabled = enabled,
                onToggle = store::toggle,
                onOpen = { opened += it },
                modifier = Modifier.fillMaxSize(),
            )
        }
    }

    private companion object {
        /** 2030-01-07 12:00 where the test runs, in minutes: the clock's own count. */
        val NOON: Long = LocalDateTime.of(2030, 1, 7, 12, 0).atZone(ZoneId.systemDefault()).toEpochSecond() / 60
    }

    private fun add(vararg texts: String) = texts.forEach(store::add)

    @Test
    fun byDayTheCircleTicksAndTheTextOpensTheList() {
        add("one", "two")
        show { Resting() }
        compose.onNodeWithContentDescription("one").assertIsOff().performTouchInput { click(Offset(10f, centerY)) }
        compose.onNodeWithContentDescription("one").assertIsOn()
        compose.onNodeWithContentDescription("two").performTouchInput { click(center) }
        assertEquals(listOf<String?>(store.tasks.value[1].id), opened)
        assertEquals(0, clockTaps)
    }

    @Test
    fun atNightATouchWakesTheClockButTalkBackStillTicks() {
        add("one")
        show { Resting(night = true) }
        val row = compose.onNodeWithContentDescription("one")
        row.performTouchInput { click(Offset(10f, centerY)) }
        row.performTouchInput { click(center) }
        row.assertIsOff()
        assertEquals(2, clockTaps)
        assertTrue(opened.isEmpty())
        row.performSemanticsAction(SemanticsActions.OnClick)
        row.assertIsOn()
    }

    @Test
    fun withTheTrayUpTheListTakesNothing() {
        add("one")
        show { Resting(enabled = false) }
        compose.onAllNodesWithContentDescription("one").assertCountEquals(0)
    }

    @Test
    fun aTickedTaskKeepsItsPlaceForAMoment() {
        add("one", "two")
        show { Resting() }
        fun top(text: String) = compose.onNodeWithContentDescription(text).fetchSemanticsNode().boundsInRoot.top
        compose.mainClock.autoAdvance = false
        compose.onNodeWithContentDescription("one").performTouchInput { click(Offset(10f, centerY)) }
        compose.mainClock.advanceTimeBy(500)
        assertTrue(top("one") < top("two"))
        compose.mainClock.advanceTimeBy(TICK_HOLD_MS)
        assertTrue(top("one") > top("two"))
    }

    @Test
    fun whatDoesNotFitIsCountedAndOpensTheList() {
        add("one", "two", "three", "four", "five", "six")
        show { Resting(height = 200) }
        compose.onAllNodesWithContentDescription("four").assertCountEquals(0)
        compose.onNodeWithText(plural(R.plurals.desk_tasks_more, 3)).performClick()
        assertEquals(listOf<String?>(null), opened)
    }

    @Test
    fun largeTextOnASmallPhoneStaysInsideAndReadsFromTheRightInArabic() {
        add("one", "two", "three", "four", "five")
        show(graphite = true, fontScale = 2f, direction = LayoutDirection.Rtl) { Resting(width = 320, height = 190, media = true) }
        val rows = listOf("one", "two").map { compose.onNodeWithContentDescription(it).fetchSemanticsNode().boundsInRoot }
        assertTrue(rows[0].bottom <= rows[1].top + 0.5f)
        rows.forEach { assertTrue(it.height >= 48f) }
        // The circle is on the right: a tap there ticks.
        compose.onNodeWithContentDescription("one").performTouchInput { click(Offset(width - 10f, centerY)) }
        compose.onNodeWithContentDescription("one").assertIsOn()
    }

    @Composable
    private fun Sheet(edit: String? = null, landscape: Boolean = false, onFirst: () -> Unit = {}) =
        DeskTasksSheet(visible = true, store = store, minute = NOON, edit = edit, landscape = landscape, onFirst = onFirst, onDismiss = {})

    @Test
    fun theFirstTaskIsAddedFromTheKeyboardAndTurnsTheListOn() {
        var firsts = 0
        show { Sheet(onFirst = { firsts++ }) }
        compose.onNodeWithText(string(R.string.desk_tasks_empty)).assertExists()
        val field = compose.onNode(hasSetTextAction())
        field.performTextInput("Water the plants")
        field.performImeAction()
        field.performTextInput("Call Sam")
        compose.onNodeWithText(string(R.string.home_add)).performClick()
        assertEquals(listOf("Water the plants", "Call Sam"), store.tasks.value.map { it.text })
        assertEquals(1, firsts)
    }

    @Test
    fun aTappedTaskOpensForChangesAndDeleteCanBeUndone() {
        add("one", "two")
        val first = store.tasks.value[0].id
        show(graphite = true) { Sheet(edit = first, landscape = true) }
        compose.onNodeWithText(string(R.string.chat_action_delete)).performScrollTo().performClick()
        assertEquals(listOf("two"), store.tasks.value.map { it.text })
        compose.onNodeWithText(string(R.string.home_undo)).performScrollTo().performClick()
        assertEquals(listOf("one", "two"), store.tasks.value.map { it.text })
    }

    @Test
    fun aTimeIsSaidWithTheTaskAndGoesOnceItsDone() {
        store.add("soon", LocalDateTime.of(2030, 1, 7, 12, 30))
        store.add("over", LocalDateTime.of(2030, 1, 7, 11, 0))
        show { Resting() }
        fun spoken(text: String) = compose.onNodeWithContentDescription(text, substring = true).fetchSemanticsNode()
            .config[SemanticsProperties.ContentDescription].single()
        assertTrue(spoken("soon").contains(string(R.string.desk_task_due, "").trim()))
        assertTrue(spoken("over").contains(string(R.string.desk_task_overdue, "").trim()))
        store.toggle(store.tasks.value[1].id)
        assertEquals("over", spoken("over"))
    }

    @Test
    fun aQuickTimeIsKeptWithTheTaskAndCanRing() {
        show(fontScale = 2f, direction = LayoutDirection.Rtl) { Sheet() }
        compose.onNode(hasSetTextAction()).performTextInput("Meeting")
        compose.onNodeWithText(string(R.string.desk_task_in_30)).performScrollTo().performClick()
        compose.onNodeWithText(string(R.string.desk_task_ring)).performScrollTo().performClick()
        compose.onNodeWithText(string(R.string.home_add)).performScrollTo().performClick()
        val task = store.tasks.value.single()
        assertTrue(task.ring)
        val minutes = java.time.Duration.between(LocalDateTime.now(), task.due).toMinutes()
        assertTrue("$minutes", minutes in 27..30)
    }

    @Test
    fun aRingingReminderSaysStopAndOffersNoDoneAtNight() {
        val task = DeskTask("a", "Meeting", due = LocalDateTime.of(2030, 1, 7, 12, 0), alerting = true, ringingSince = 1L)
        val said = mutableListOf<String>()
        var night by mutableStateOf(false)
        show { ReminderPill(task, NOON, night, onStop = { said += "stop" }, onSnooze = { said += "snooze" }, onDone = { said += "done" }) }
        compose.onNodeWithContentDescription(string(R.string.desk_task_snooze)).performClick()
        compose.onNodeWithText(string(R.string.action_done)).performClick()
        compose.onNodeWithText("Meeting").performClick()
        compose.onNodeWithText(string(R.string.action_stop)).performClick()
        assertEquals(listOf("snooze", "done", "stop", "stop"), said)
        night = true
        compose.waitForIdle()
        compose.onNodeWithText(string(R.string.action_done)).assertDoesNotExist()
    }

    @Test
    fun aLockedPhoneDoesNotSayWhatTheReminderIs() {
        var stopped = false
        show {
            TaskReminderScreen(
                text = null,
                due = LocalDateTime.of(2030, 1, 7, 12, 0),
                ringing = true,
                onStop = { stopped = true },
                onSnooze = {},
                onDone = {},
            )
        }
        compose.onNodeWithText(string(R.string.desk_task_reminder)).assertExists()
        assertFalse(stopped)
        compose.onNodeWithText(string(R.string.action_stop)).performClick()
        assertTrue(stopped)
    }

    @Test
    fun talkBackCanSortDeleteAndEditARow() {
        add("one", "two", "three")
        show { Sheet() }
        fun actions(text: String) = compose.onNodeWithContentDescription(text).fetchSemanticsNode().config
            .getOrNull(SemanticsActions.CustomActions).orEmpty()
        assertEquals(
            listOf(
                string(R.string.chat_action_edit),
                string(R.string.home_move_card_down, "one"),
                string(R.string.chat_action_delete),
            ),
            actions("one").map { it.label },
        )
        val down = actions("one").single { it.label == string(R.string.home_move_card_down, "one") }
        compose.runOnUiThread { down.action() }
        assertEquals(listOf("two", "one", "three"), store.tasks.value.map { it.text })
        assertEquals("two", compose.onNodeWithContentDescription("two").fetchSemanticsNode().config[SemanticsProperties.ContentDescription].single())
    }
}
