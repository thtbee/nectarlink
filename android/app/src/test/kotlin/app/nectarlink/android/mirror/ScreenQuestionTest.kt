// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Intent
import android.os.Looper
import android.os.SystemClock
import androidx.activity.ComponentActivity
import app.nectarlink.android.R
import app.nectarlink.android.mirror.AppWindowRequests.AppWindowAskActivity
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowLooper
import org.robolectric.shadows.ShadowSystemClock
import org.robolectric.shadows.ShadowToast
import java.time.Duration
import java.util.concurrent.CopyOnWriteArrayList

/** The question for a PC that has to ask: what each answer does, and none. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ScreenQuestionTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val refused = mutableListOf<String>()
    private val tellPc = MirrorConsentActivity.onRefused
    private val opened = CopyOnWriteArrayList<UInt>()
    private val ended = mutableListOf<Pair<UInt, String?>>()

    @Before
    fun aPcThatHasToAsk() {
        days++
        // Long after any tap of a PC in another test.
        ShadowSystemClock.advanceBy(Duration.ofDays(days))
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        MirrorConsentActivity.onRefused = { _, pc -> refused += pc }
        MirrorAsk.set(app, PC, true)
    }

    @After
    fun over() {
        MirrorConsentActivity.onRefused = tellPc
        AppWindowRequests.refuse(app, PC)
        MirrorAsk.set(app, PC, false)
        manager.cancelAll()
    }

    private fun request(soundOnly: Boolean = false, audio: Boolean = soundOnly) =
        MirrorRequest(pcId = PC, maxSize = 1920, fps = 60, bitrate = 8_000_000, audio = audio, soundOnly = soundOnly)

    private fun askForScreen(request: MirrorRequest = request()): Notification {
        assertTrue(MirrorRequests.ask(app, request, "Studio", open = false))
        return shadowOf(manager).allNotifications.single()
    }

    private fun askForApp(session: UInt = 1u, label: String = "Maps") {
        val refused = { reason: String? -> ended += session to reason }
        assertTrue(AppWindowRequests.ask(app, PC, session, "Studio", label, refused) { opened += session })
    }

    private fun Notification.says(key: String) = extras.getCharSequence(key).toString()

    private fun Notification.answer(label: Int) = actions.single { it.title == app.getString(label) }

    /** Taps an answer that opens a screen, as Android does once the phone is unlocked. */
    private inline fun <reified T : ComponentActivity> tap(action: Notification.Action): T {
        assertTrue("a locked phone wants its unlock first", action.isAuthenticationRequired)
        val intent = shadowOf(action.actionIntent).savedIntent
        assertEquals(T::class.java.name, intent.component?.className)
        return Robolectric.buildActivity(T::class.java, intent).setup().get()
    }

    private fun notNow(action: Notification.Action) {
        val intent = shadowOf(action.actionIntent).savedIntent
        (Class.forName(intent.component!!.className).getDeclaredConstructor().newInstance() as BroadcastReceiver).onReceive(app, intent)
    }

    private fun press(button: Int) {
        (ShadowDialog.getLatestDialog() as AlertDialog).getButton(button).performClick()
        ShadowLooper.idleMainLooper()
    }

    private fun androidAsks(screen: Activity) = shadowOf(screen).peekNextStartedActivityForResult() != null

    private fun pass(ms: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))

    private fun waitForOpened(vararg sessions: UInt) {
        val until = System.nanoTime() + 5_000_000_000
        while (opened.size < sessions.size && System.nanoTime() < until) Thread.sleep(5)
        assertEquals(sessions.toSet(), opened.toSet())
    }

    /** That PC just tapped here itself. */
    private fun pcTaps() {
        PcInput.pointerEntered(PC)
        PcInput.buttons(app, PC, 1)
        PcInput.buttons(app, PC, 0)
        PcInput.pointerLeft(PC)
    }

    @Test
    fun `it says which PC and has three answers`() {
        val asked = askForScreen()
        assertEquals("Studio wants to see your screen", asked.says(Notification.EXTRA_TITLE))
        assertEquals(listOf("Allow", "Always allow this PC", "Not now"), asked.actions.map { it.title.toString() })
        manager.cancelAll()
        askForApp()
        val window = shadowOf(manager).allNotifications.single()
        assertEquals("Studio wants to open Maps", window.says(Notification.EXTRA_TITLE))
        assertEquals(listOf("Allow", "Always allow this PC", "Not now"), window.actions.map { it.title.toString() })
    }

    @Test
    fun `without asking the request is as it always was`() {
        MirrorAsk.set(app, PC, false)
        val asked = askForScreen()
        assertNull(asked.actions)
        assertEquals(app.getString(R.string.mirror_request_text_android), asked.says(Notification.EXTRA_TEXT))
    }

    @Test
    fun `Allow is for now, for the screen and app windows alike`() {
        val screen = tap<MirrorConsentActivity>(askForScreen().answer(R.string.action_allow))
        assertTrue("no second question of ours", androidAsks(screen))
        assertTrue("the notification went", shadowOf(manager).allNotifications.isEmpty())
        assertFalse(MirrorAsk.mustAsk(app, PC))
        assertTrue("the switch stays", MirrorAsk.isOn(app, PC))
        ShadowSystemClock.advanceBy(Duration.ofMillis(ScreenYes.AFTER_MS))
        assertTrue(MirrorAsk.mustAsk(app, PC))
        assertTrue(refused.isEmpty())
    }

    @Test
    fun `Always allow this PC is for good`() {
        val screen = tap<MirrorConsentActivity>(askForScreen().answer(R.string.action_always_allow_pc))
        assertTrue(androidAsks(screen))
        assertFalse(MirrorAsk.isOn(app, PC))
        ShadowSystemClock.advanceBy(Duration.ofDays(1))
        assertFalse(MirrorAsk.mustAsk(app, PC))
        assertTrue("only this PC", MirrorAsk.pcs(app).value.none { it == PC })
    }

    @Test
    fun `Not now tells the PC`() {
        notNow(askForScreen().answer(R.string.action_not_now))
        assertEquals(listOf(PC), refused)
        assertTrue(shadowOf(manager).allNotifications.isEmpty())
        assertTrue(MirrorAsk.mustAsk(app, PC))
    }

    @Test
    fun `the question on the screen has the same answers`() {
        fun open() = Robolectric.buildActivity(MirrorConsentActivity::class.java, request(audio = true).toIntent(Intent())).setup().get()
        var screen = open()
        press(AlertDialog.BUTTON_NEGATIVE)
        assertEquals(listOf(PC), refused)
        assertTrue(screen.isFinishing)

        open()
        press(AlertDialog.BUTTON_POSITIVE)
        assertFalse(MirrorAsk.mustAsk(app, PC))
        assertTrue(MirrorAsk.isOn(app, PC))
        ScreenYes.takeBack(PC)

        screen = open()
        press(AlertDialog.BUTTON_NEUTRAL)
        assertFalse(MirrorAsk.isOn(app, PC))
        assertFalse(screen.isFinishing)
    }

    @Test
    fun `a yes to the sound alone isn't one to the screen`() {
        tap<MirrorConsentActivity>(askForScreen(request(soundOnly = true)).answer(R.string.action_allow))
        assertTrue(MirrorAsk.mustAsk(app, PC))
    }

    @Test
    fun `the PC's own tap answers nothing`() {
        val asked = askForScreen()
        for (answer in listOf(R.string.action_allow, R.string.action_always_allow_pc)) {
            pcTaps()
            assertTrue(tap<MirrorConsentActivity>(asked.answer(answer)).isFinishing)
            assertTrue(MirrorAsk.isOn(app, PC) && MirrorAsk.mustAsk(app, PC))
        }
        assertEquals("the question waits on", 1, shadowOf(manager).allNotifications.size)
        manager.cancelAll()
        askForApp()
        val window = shadowOf(manager).allNotifications.single()
        pcTaps()
        assertTrue(tap<AppWindowAskActivity>(window.answer(R.string.action_always_allow_pc)).isFinishing)
        assertTrue(MirrorAsk.isOn(app, PC))
        assertTrue(opened.isEmpty())
    }

    @Test
    fun `one Allow opens every app window that waits`() {
        askForApp(1u, "Maps")
        askForApp(2u, "Notes")
        val asked = shadowOf(manager).allNotifications.single()
        tap<AppWindowAskActivity>(asked.answer(R.string.action_allow))
        waitForOpened(1u, 2u)
        assertFalse("nor does the screen ask now", MirrorAsk.mustAsk(app, PC))
        pass(AppWindowRequests.TIMEOUT_MS)
        assertTrue("nobody gave up on them", ended.isEmpty())
    }

    @Test
    fun `Always and Not now for an app window`() {
        askForApp(1u)
        notNow(shadowOf(manager).allNotifications.single().answer(R.string.action_not_now))
        assertEquals(listOf<Pair<UInt, String?>>(1u to null), ended)
        assertTrue(MirrorAsk.mustAsk(app, PC))
        askForApp(2u)
        tap<AppWindowAskActivity>(shadowOf(manager).allNotifications.single().answer(R.string.action_always_allow_pc))
        waitForOpened(2u)
        assertFalse(MirrorAsk.isOn(app, PC))
    }

    @Test
    fun `without an answer the PC hears where to tap, and a late yes is for the next try`() {
        askForApp()
        pass(AppWindowRequests.TIMEOUT_MS - 1)
        assertTrue(ended.isEmpty())
        pass(1)
        assertEquals(listOf<Pair<UInt, String?>>(1u to app.getString(R.string.app_window_no_answer)), ended)
        // The question is still there.
        tap<AppWindowAskActivity>(shadowOf(manager).allNotifications.single().answer(R.string.action_allow))
        assertTrue(opened.isEmpty())
        assertEquals("Allowed. Open the app again on Studio.", ShadowToast.getTextOfLatestToast())
        assertFalse(MirrorAsk.mustAsk(app, PC))
    }

    @Test
    fun `a window its PC gave up on takes only its own question away`() {
        askForApp(1u)
        askForApp(2u)
        AppWindowRequests.forget(app, PC, 1u)
        assertEquals(1, shadowOf(manager).allNotifications.size)
        AppWindowRequests.forget(app, PC, 2u)
        assertTrue(shadowOf(manager).allNotifications.isEmpty())
    }

    @Test
    fun `a yes lasts while the PC sees anything, and a minute more`() {
        val now = SystemClock.elapsedRealtime()
        ScreenYes.give(PC, now)
        val later = now + 3 * 3_600_000L
        assertTrue(ScreenYes.covers(PC, seen = true, now = later))
        ScreenYes.ended(PC, later)
        assertTrue(ScreenYes.covers(PC, seen = false, now = later + ScreenYes.AFTER_MS - 1))
        assertFalse(ScreenYes.covers(PC, seen = false, now = later + ScreenYes.AFTER_MS))
        // Stopped on the phone.
        ScreenYes.give(PC, later)
        ScreenYes.takeBack(PC)
        assertFalse(ScreenYes.covers(PC, seen = false, now = later))
        ScreenYes.ended(PC, later)
        assertFalse("an end gives no yes", ScreenYes.covers(PC, seen = true, now = later))
    }

    @Test
    fun `the switch changed during a view counts from the next request`() {
        ScreenYes.give(PC)
        assertFalse(MirrorAsk.mustAsk(app, PC))
        // Turned on by hand: the yes from before is over, and nothing brings it back.
        MirrorAsk.set(app, PC, true)
        assertTrue(MirrorAsk.mustAsk(app, PC))
        ScreenYes.ended(PC)
        assertTrue(MirrorAsk.mustAsk(app, PC))
        MirrorAsk.set(app, PC, false)
        assertFalse(MirrorAsk.mustAsk(app, PC))
    }

    @Test
    fun `the sign makes a sound once a day for each PC`() {
        fun sees(vararg pcs: String, day: Long) = ScreenNotice.firstToday(app, pcs.toList(), day)
        assertTrue(sees(PC, day = 100))
        assertFalse(sees(PC, day = 100))
        assertTrue("another PC is news", sees(PC, "other", day = 100))
        assertFalse(sees("other", day = 100))
        assertTrue(sees(PC, day = 101))
        shadowOf(manager).setNotificationsEnabled(false)
        assertFalse(sees(PC, day = 102))
        shadowOf(manager).setNotificationsEnabled(true)
        assertTrue("nobody could see it before", sees(PC, day = 102))
    }

    @Test
    fun `the loud sign comes up, the quiet one doesn't`() {
        MirrorService.createChannel(app)
        val loud = ScreenNotice.builder(app, loud = true, since = 5).setSmallIcon(R.drawable.ic_notification).build()
        val quiet = ScreenNotice.builder(app, loud = false, since = 5).setSmallIcon(R.drawable.ic_notification).build()
        assertEquals(NotificationManager.IMPORTANCE_HIGH, manager.getNotificationChannel(loud.channelId).importance)
        assertNotNull(manager.getNotificationChannel(loud.channelId).sound)
        assertEquals(NotificationManager.IMPORTANCE_LOW, manager.getNotificationChannel(quiet.channelId).importance)
        for (sign in listOf(loud, quiet)) {
            assertEquals(5L, sign.`when`)
            assertTrue(sign.extras.getBoolean(Notification.EXTRA_SHOW_CHRONOMETER))
        }
    }

    private companion object {
        const val PC = "studio-pc"
        var days = 400L
    }
}
