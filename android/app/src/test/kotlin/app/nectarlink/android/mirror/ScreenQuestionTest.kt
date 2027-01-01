// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.Manifest
import android.app.Activity
import android.app.ActivityManager
import android.app.AlertDialog
import android.app.Application
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Looper
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.elevated.DeviceControl
import app.nectarlink.android.elevated.ElevatedDisplayStream
import app.nectarlink.android.mirror.AppWindowRequests.AppWindowAskActivity
import app.nectarlink.android.mirror.ScreenYes.Sight
import app.nectarlink.core.DeviceInput
import app.nectarlink.core.MirrorEndReason
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.MirrorOptions
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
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
        lock(false)
        PcInput.answeredByPc(app)
        PcInput.phone = null
        // The next test's clock starts over: this one's last tap would look recent to it.
        PcInput::class.java.getDeclaredField("lastTapMs").apply { isAccessible = true }.setLong(PcInput, 0L)
        // The app notes each request's number before it asks. These tests ask without that.
        (MirrorRequests::class.java.getDeclaredField("newest").apply { isAccessible = true }.get(MirrorRequests) as MutableMap<*, *>).clear()
    }

    private fun request(soundOnly: Boolean = false, audio: Boolean = soundOnly) =
        MirrorRequest(pcId = PC, maxSize = 1920, fps = 60, bitrate = 8_000_000, audio = audio, soundOnly = soundOnly)

    private fun askForScreen(request: MirrorRequest = request()): Notification {
        assertTrue(MirrorRequests.ask(app, request, "Studio", open = false))
        // Beside it only silent ones, which NotificationCompat puts in a group: a sign that the screen is seen.
        val question = shadowOf(manager).allNotifications.single { it.group != NotificationCompat.GROUP_KEY_SILENT }
        assertNotNull("in Android's bundle of the app, a tap would open Home", question.group)
        return question
    }

    private fun askForApp(session: UInt = 1u, label: String = "Maps") {
        val refused = { why: AppWindowRequests.Unasked? -> ended += session to why?.let { app.getString(it.text) } }
        AppWindowRequests.ask(app, PC, session, "Studio", label, refused) { opened += session }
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

    /** Android keeps one PendingIntent for all that differ only in their extras. */
    @Test
    fun `the buttons of one question stay with it when the PC asks another`() {
        fun asked(action: Notification.Action) = shadowOf(action.actionIntent).savedIntent
        for (soundFirst in listOf(true, false)) {
            val first = askForScreen(request(soundOnly = soundFirst))
            val second = askForScreen(request(soundOnly = !soundFirst))
            for ((question, sound) in listOf(first to soundFirst, second to !soundFirst)) {
                assertEquals(3, question.actions.size)
                for (action in question.actions) assertEquals(action.title.toString(), sound, MirrorRequest.of(asked(action))?.soundOnly)
                assertEquals(sound, MirrorRequest.of(shadowOf(question.contentIntent).savedIntent)?.soundOnly)
            }
        }
        val sound = askForScreen(request(soundOnly = true))
        askForScreen()
        tap<MirrorConsentActivity>(sound.answer(R.string.action_allow))
        assertTrue("a yes to the sound is only that", MirrorAsk.mustAsk(app, PC))
    }

    /** Android brings a screen's old question to the front instead of opening another that differs only in its extras. */
    @Test
    fun `two PCs' questions are two screens`() {
        fun screen(pc: String, soundOnly: Boolean = false) =
            MirrorRequests.consentIntent(app, request(soundOnly).copy(pcId = pc), "Studio")
        fun window(pc: String): Intent {
            manager.cancelAll()
            AppWindowRequests.ask(app, pc, 1u, "Studio", "Maps", {}) {}
            val question = shadowOf(shadowOf(manager).allNotifications.single().contentIntent).savedIntent
            AppWindowRequests.forget(app, pc, 1u)
            return question
        }
        val questions = listOf(screen(PC), screen("other"), screen(PC, soundOnly = true), window(PC), window("other"))
        for (question in questions) {
            assertTrue(question.flags and Intent.FLAG_ACTIVITY_NEW_DOCUMENT != 0)
            assertEquals(1, questions.count { it.component == question.component && it.data == question.data })
        }
        assertTrue("the same question again is the same screen", screen(PC).filterEquals(screen(PC)))
    }

    @Test
    fun `after a no the PC waits, longer each time`() {
        shadowOf(app).clearNextStartedActivities()
        fun ask() = MirrorRequests.ask(app, request(), "Studio")
        fun questions() = shadowOf(manager).allNotifications.size
        for ((i, pause) in AskPause.PAUSES_MS.withIndex()) {
            notNow(askForScreen().answer(R.string.action_not_now))
            refused.clear()
            pass(pause - 1_000)
            assertTrue("the PC's request is taken", ask())
            assertEquals("nobody is asked, no $i", 0, questions())
            pass(AppWindowRequests.CANT_ASK_MS)
            assertEquals("and it hears no", listOf(PC), refused)
            assertTrue("nor for the sound", MirrorRequests.ask(app, request(soundOnly = true), "Studio"))
            ended.clear()
            askForApp()
            pass(AppWindowRequests.CANT_ASK_MS)
            assertEquals("nor for an app window", listOf<Pair<UInt, String?>>(1u to null), ended)
            assertEquals("the sound hears no as well", listOf(PC, PC), refused)
            assertTrue("no question opened by itself", shadowOf(app).nextStartedActivity == null)

            assertTrue(ask())
            assertEquals("asked again, no $i", 1, questions())
            assertNull("only as a notification", shadowOf(app).nextStartedActivity)
        }
        // With none said for a while, it's all as at first.
        pass(AskPause.QUIET_MS)
        assertTrue(ask())
        assertNotNull(shadowOf(app).nextStartedActivity)
        notNow(askForScreen().answer(R.string.action_not_now))
        pass(AskPause.PAUSES_MS[0])
        assertFalse(AskPause.holds(PC))
        assertFalse("a PC of its own", AskPause.quiet("other"))
    }

    @Test
    fun `a yes to Android's own question ends the pause as well`() {
        MirrorAsk.set(app, PC, false)
        fun androidSays(result: Int) {
            val screen = Robolectric.buildActivity(MirrorConsentActivity::class.java, request().toIntent(Intent())).setup().get()
            val android = shadowOf(screen).nextStartedActivityForResult
            shadowOf(screen).receiveResult(android.intent, result, Intent())
        }
        androidSays(Activity.RESULT_CANCELED)
        assertTrue(AskPause.holds(PC))
        androidSays(Activity.RESULT_OK)
        assertFalse(AskPause.holds(PC) || AskPause.quiet(PC))
    }

    @Test
    fun `a touch beside the question is no answer`() {
        fun question() = shadowOf(ShadowDialog.getLatestDialog())
        Robolectric.buildActivity(MirrorConsentActivity::class.java, request(audio = true).toIntent(Intent())).setup()
        assertFalse(question().isCancelableOnTouchOutside)
        assertTrue("Back is", question().isCancelable)
        MirrorAsk.set(app, PC, false)
        Robolectric.buildActivity(MirrorConsentActivity::class.java, request(audio = true).toIntent(Intent())).setup()
        assertFalse("nor for a PC that needn't ask", question().isCancelableOnTouchOutside)
        MirrorAsk.set(app, PC, true)
        askForApp()
        val content = shadowOf(shadowOf(manager).allNotifications.single().contentIntent).savedIntent
        Robolectric.buildActivity(AppWindowAskActivity::class.java, content).setup()
        assertFalse(question().isCancelableOnTouchOutside)
        assertTrue(refused.isEmpty() && !AskPause.quiet(PC))
    }

    @Test
    fun `a question that opens after its no doesn't show`() {
        val question = MirrorRequests.consentIntent(app, request(), "Studio").putExtra(MirrorRequests.OPENED_UNASKED, true)
        pass(10)
        notNow(askForScreen().answer(R.string.action_not_now))
        assertTrue(Robolectric.buildActivity(MirrorConsentActivity::class.java, question).setup().get().isFinishing)
    }

    @Test
    fun `a PC that waits on is told when nobody answered`() {
        askForScreen()
        pass(MirrorRequests.PC_WAITS_MS - 1_000)
        askForScreen()
        pass(MirrorRequests.PC_WAITS_MS - 1_000)
        assertTrue("it asked again", refused.isEmpty())
        pass(1_000)
        assertEquals(listOf(PC), refused)
        askForScreen(request(soundOnly = true))
        pass(MirrorRequests.PC_WAITS_MS)
        assertEquals("not for the sound", 1, refused.size)
    }

    private fun service() = Robolectric.buildService(MirrorService::class.java).create().get()

    private fun setStatic(field: String, value: Any?) =
        MirrorService::class.java.getDeclaredField(field).apply { isAccessible = true }.set(null, value)

    private fun MirrorService.stopTapped() {
        onStartCommand(Intent().setAction("app.nectarlink.android.mirror.STOP"), 0, 1)
        ShadowLooper.idleMainLooper()
    }

    @Test
    fun `Stop also ends a mirror that is only starting`() {
        val service = service()
        fun stops() = ShareStops.count(PC, Sight.SCREEN)
        ScreenYes.give(PC)
        assertTrue(MirrorService.launchElevated(app, request(), stops()))
        val start = shadowOf(app).nextStartedService
        service.stopTapped()
        service.onStartCommand(start, 0, 2)
        ShadowLooper.idleMainLooper()
        assertEquals("the PC doesn't wait", listOf(PC), refused)
        assertTrue(MirrorAsk.mustAsk(app, PC))
        assertFalse(MirrorService.sharesScreenWith(PC))

        // One that waits for the session before it to end.
        ScreenYes.give(PC)
        val pending = Class.forName(MirrorService::class.java.name + "\$Companion\$PendingElevated").declaredConstructors.single()
            .apply { isAccessible = true }.newInstance(app, request(), SystemClock.elapsedRealtime(), stops())
        setStatic("pendingElevated", pending)
        service.stopTapped()
        assertNull(shadowOf(app).nextStartedService)
        assertEquals(listOf(PC, PC), refused)
        assertTrue(MirrorAsk.mustAsk(app, PC))
        assertFalse("allowed before the stop", MirrorService.startElevated(app, request(), stops() - 1))
    }

    @Test
    fun `a yes while another PC has the screen says so, here and there`() {
        val service = service()
        MirrorService::class.java.getDeclaredField("pcId").apply { isAccessible = true }.set(service, "other")
        setStatic("current", service)
        try {
            val screen = tap<MirrorConsentActivity>(askForScreen().answer(R.string.action_allow))
            assertTrue(screen.isFinishing)
            assertFalse("Android isn't asked for nothing", androidAsks(screen))
            assertEquals(listOf(PC), refused)
            assertTrue(ShadowToast.getTextOfLatestToast().startsWith("Already shared with"))
            // The other one took it while Android asked.
            MirrorService.start(app, request(), Activity.RESULT_OK, Intent())
            assertEquals(listOf(PC, PC), refused)
            // Its own second start is only late.
            MirrorService.start(app, request().copy(pcId = "other"), Activity.RESULT_OK, Intent())
            assertEquals(2, refused.size)
        } finally {
            setStatic("current", null)
        }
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
        pass(AskPause.PAUSES_MS[0])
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
        val hour = 3_600_000L
        ScreenYes.give(PC, now = 0)
        ScreenYes.sees(PC, Sight.SCREEN, now = 5_000)
        ScreenYes.sees(PC, Sight.APP_WINDOWS, now = hour)
        ScreenYes.ended(PC, Sight.SCREEN, now = 2 * hour)
        assertTrue("an app window is still open", ScreenYes.covers(PC, now = 3 * hour))
        ScreenYes.ended(PC, Sight.APP_WINDOWS, now = 3 * hour)
        assertTrue(ScreenYes.covers(PC, now = 3 * hour + ScreenYes.AFTER_MS - 1))
        assertFalse(ScreenYes.covers(PC, now = 3 * hour + ScreenYes.AFTER_MS))
        assertFalse("a PC of its own", ScreenYes.covers("other", now = 3 * hour))
    }

    /** What the phone's sound does to a yes: nothing, whenever it ends. */
    @Test
    fun `a yes that's over stays over`() {
        val hour = 3_600_000L
        // Mirrored in the morning. In the evening only the sound plays, and the PC ends it.
        ScreenYes.give(PC, now = 0)
        ScreenYes.sees(PC, Sight.SCREEN, now = 1_000)
        ScreenYes.ended(PC, Sight.SCREEN, now = 10_000)
        for (sight in Sight.entries) ScreenYes.ended(PC, sight, now = 2 * hour)
        ScreenYes.sees(PC, Sight.SCREEN, now = 2 * hour)
        assertFalse(ScreenYes.covers(PC, now = 2 * hour))

        // Sound started within the minute, and running for hours.
        ScreenYes.give(PC, now = 0)
        ScreenYes.sees(PC, Sight.SCREEN, now = 1_000)
        ScreenYes.ended(PC, Sight.SCREEN, now = 10_000)
        assertTrue(ScreenYes.covers(PC, now = 40_000))
        ScreenYes.ended(PC, Sight.SCREEN, now = 50_000)
        assertFalse("the sound's end in that minute adds nothing", ScreenYes.covers(PC, now = 10_000 + ScreenYes.AFTER_MS))
        ScreenYes.ended(PC, Sight.SCREEN, now = 5 * hour)
        assertFalse(ScreenYes.covers(PC, now = 5 * hour))
    }

    @Test
    fun `Stop ends the yes, and an end gives none`() {
        ScreenYes.give(PC, now = 0)
        ScreenYes.sees(PC, Sight.SCREEN, now = 1)
        ScreenYes.takeBack(PC)
        ScreenYes.ended(PC, Sight.SCREEN, now = 2)
        assertFalse(ScreenYes.covers(PC, now = 2))
    }

    @Test
    fun `the switch changed during a view counts from the next request`() {
        ScreenYes.give(PC)
        ScreenYes.sees(PC, Sight.SCREEN)
        assertFalse(MirrorAsk.mustAsk(app, PC))
        // Turned on by hand: the yes from before is over, and nothing brings it back.
        MirrorAsk.set(app, PC, true)
        assertTrue(MirrorAsk.mustAsk(app, PC))
        ScreenYes.ended(PC, Sight.SCREEN)
        assertTrue(MirrorAsk.mustAsk(app, PC))
        MirrorAsk.set(app, PC, false)
        assertFalse(MirrorAsk.mustAsk(app, PC))
    }

    /** Both questions of the PC are up; [answer] is given to the screen's, or to the app window's. */
    private fun answerOne(toScreen: Boolean, answer: Int) {
        manager.cancelAll()
        MirrorAsk.set(app, PC, true)
        val screen = askForScreen()
        askForApp()
        val window = shadowOf(manager).allNotifications.single { it.says(Notification.EXTRA_TITLE).endsWith("Maps") }
        val action = (if (toScreen) screen else window).answer(answer)
        when {
            answer == R.string.action_not_now -> notNow(action)
            toScreen -> tap<MirrorConsentActivity>(action)
            else -> tap<AppWindowAskActivity>(action)
        }
        ShadowLooper.idleMainLooper()
    }

    @Test
    fun `one answer settles both questions`() {
        for (toScreen in listOf(true, false)) {
            opened.clear()
            answerOne(toScreen, R.string.action_always_allow_pc)
            waitForOpened(1u)
            assertTrue("the app window's went", shadowOf(manager).allNotifications.none { it.says(Notification.EXTRA_TITLE).endsWith("Maps") })
            assertTrue("no question is left", shadowOf(manager).allNotifications.none { !it.actions.isNullOrEmpty() })

            refused.clear()
            ended.clear()
            answerOne(toScreen, R.string.action_not_now)
            assertTrue(shadowOf(manager).allNotifications.isEmpty())
            assertEquals(listOf(PC), refused)
            assertEquals(listOf<Pair<UInt, String?>>(1u to null), ended)
            assertTrue(MirrorAsk.mustAsk(app, PC))
        }
    }

    @Test
    fun `a yes to the sound takes the app window's question away and doesn't answer it`() {
        val sound = askForScreen(request(soundOnly = true))
        askForApp()
        tap<MirrorConsentActivity>(sound.answer(R.string.action_allow))
        assertTrue(shadowOf(manager).allNotifications.isEmpty())
        assertTrue(opened.isEmpty())
        assertEquals(listOf<Pair<UInt, String?>>(1u to app.getString(R.string.app_window_no_answer)), ended)
    }

    /** What's on the screen goes with an answer in the notification, with the PC's giving up, and after two minutes. */
    @Test
    fun `a question on the screen doesn't outlive its answer`() {
        fun shown(at: Long = SystemClock.elapsedRealtime()) = Robolectric.buildActivity(
            MirrorConsentActivity::class.java,
            MirrorRequests.consentIntent(app, request(), "Studio").putExtra(MirrorRequests.OPENED_UNASKED, true).putExtra("askedAt", at),
        ).setup().get()

        var question = shown()
        assertFalse(question.isFinishing)
        notNow(askForScreen().answer(R.string.action_not_now))
        ShadowLooper.idleMainLooper()
        assertTrue("answered in the notification", question.isFinishing)
        assertEquals("once", listOf(PC), refused)

        question = shown()
        MirrorRequests.dismiss(app, PC)
        ShadowLooper.idleMainLooper()
        assertTrue("the PC gave up", question.isFinishing)

        question = shown()
        pass(OpenQuestions.STAYS_MS)
        assertTrue("nobody waits any more", question.isFinishing)
        assertTrue("nor for one that opens late", shown(at = SystemClock.elapsedRealtime() - OpenQuestions.STAYS_MS).isFinishing)
        assertTrue("only a real no counts as one", refused.size == 1 && !ScreenYes.covers(PC))
    }

    @Test
    fun `an app window's question on the screen goes with it`() {
        askForApp()
        val content = shadowOf(shadowOf(manager).allNotifications.single().contentIntent).savedIntent
        val question = Robolectric.buildActivity(AppWindowAskActivity::class.java, content).setup().get()
        assertFalse(question.isFinishing)
        AppWindowRequests.forget(app, PC, 1u)
        ShadowLooper.idleMainLooper()
        assertTrue(question.isFinishing)
        assertTrue(ended.isEmpty())
    }

    @Test
    fun `Not now for an app window ends a yes from before`() {
        ScreenYes.give(PC)
        AppWindowRequests.refuse(app, PC)
        assertTrue(MirrorAsk.mustAsk(app, PC))
    }

    @Test
    fun `with notifications off the PC hears to turn them on`() {
        fun cantAsk() {
            ended.clear()
            askForApp()
            assertTrue("after the PC knows its request came", ended.isEmpty())
            pass(AppWindowRequests.CANT_ASK_MS)
            assertEquals(listOf<Pair<UInt, String?>>(1u to app.getString(R.string.app_window_cant_ask)), ended)
        }
        shadowOf(manager).setNotificationsEnabled(false)
        // With NectarLink open the question comes up in it all the same.
        assertTrue(MirrorRequests.inForeground(app))
        shadowOf(app).clearNextStartedActivities()
        askForApp()
        assertEquals(AppWindowAskActivity::class.java.name, shadowOf(app).nextStartedActivity.component?.className)
        pass(AppWindowRequests.CANT_ASK_MS)
        assertTrue(ended.isEmpty())
        AppWindowRequests.refuse(app, PC)
        pass(AskPause.QUIET_MS)

        val activities = shadowOf(app.getSystemService(ActivityManager::class.java))
        val processes = app.getSystemService(ActivityManager::class.java).runningAppProcesses
        activities.setProcesses(emptyList())
        cantAsk()
        shadowOf(manager).setNotificationsEnabled(true)
        // Only these turned off.
        manager.deleteNotificationChannel("mirror_requests")
        manager.createNotificationChannel(NotificationChannel("mirror_requests", "off", NotificationManager.IMPORTANCE_NONE))
        cantAsk()
        assertFalse("the same for the screen", MirrorRequests.ask(app, request(), "Studio", open = false))
        manager.deleteNotificationChannel("mirror_requests")
        activities.setProcesses(processes)
    }

    private fun lock(locked: Boolean) = shadowOf(app.getSystemService(KeyguardManager::class.java)).setKeyguardLocked(locked)

    /** Whoever tapped on the lock screen: the question opens only after the unlock. */
    @Test
    fun `a PC's tap on a locked phone stays its tap until after the unlock`() {
        PcInput.phone = app
        val owner = Robolectric.buildActivity(Activity::class.java).get()
        for (tapper in listOf(PC, "another-pc")) for (told in listOf(true, false)) {
            val asked = askForScreen()
            lock(true)
            PcInput.pointerEntered(tapper)
            PcInput.buttons(app, tapper, 1)
            PcInput.buttons(app, tapper, 0)
            PcInput.pointerLeft(tapper)
            ShadowSystemClock.advanceBy(Duration.ofSeconds(30))
            assertTrue("a screen it opens, even if Android still says locked", PcInput.answeredByPc(owner))
            assertFalse("the owner's tap on a button there", answeredInReceiver())
            lock(false)
            if (told) {
                app.sendBroadcast(Intent(Intent.ACTION_USER_PRESENT))
                ShadowLooper.idleMainLooper()
            }
            assertTrue(tap<MirrorConsentActivity>(asked.answer(R.string.action_always_allow_pc)).isFinishing)
            assertTrue("$tapper, unlock told: $told", MirrorAsk.isOn(app, PC) && MirrorAsk.mustAsk(app, PC))
            // The owner's own tap, later.
            ShadowSystemClock.advanceBy(Duration.ofMillis(PcInput.PC_TAP_MS))
            assertFalse(PcInput.answeredByPc(app))
        }
        // An unlock long ago that nobody tapped before changes nothing.
        lock(true)
        lock(false)
        assertFalse(PcInput.answeredByPc(app))
    }

    /** Whether an answer that a notification's button gives to a receiver counts as a PC's. */
    private fun answeredInReceiver(): Boolean {
        var byPc: Boolean? = null
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                byPc = PcInput.answeredByPc(context)
            }
        }
        ContextCompat.registerReceiver(app, receiver, IntentFilter("test.ANSWER"), ContextCompat.RECEIVER_NOT_EXPORTED)
        app.sendBroadcast(Intent("test.ANSWER").setPackage(app.packageName))
        ShadowLooper.idleMainLooper()
        app.unregisterReceiver(receiver)
        return checkNotNull(byPc)
    }

    @Test
    fun `an answer on the lock screen itself goes by the two seconds`() {
        PcInput.phone = app
        lock(true)
        pcTaps()
        assertTrue("right after the PC's tap", answeredInReceiver())
        ShadowSystemClock.advanceBy(Duration.ofSeconds(30))
        assertFalse(answeredInReceiver())
    }

    /** A finger that moves, or a button held, doesn't ask Android each time; its press and its end do. */
    @Test
    fun `a press that began before the lock counts as it ends`() {
        PcInput.phone = app
        val owner = Robolectric.buildActivity(Activity::class.java).get()
        PcInput.pointerEntered(PC)
        MirrorAsk.set(app, PC, false)
        fun late() = ShadowSystemClock.advanceBy(Duration.ofSeconds(30))
        PcInput.buttons(app, PC, 1)
        lock(true)
        PcInput.buttons(app, PC, 1)
        late()
        assertFalse("only held", PcInput.answeredByPc(owner))
        PcInput.buttons(app, PC, 0)
        late()
        assertTrue("let go on the locked phone", PcInput.answeredByPc(owner))
        lock(false)
        assertTrue(PcInput.answeredByPc(owner))
        late()

        fun pad(buttons: Int, stick: Int) =
            PcInput.takes(app, PC, MirrorInputEvent.Gamepad(buttons.toUShort(), stick.toShort(), 0, 0, 0, 0u.toUByte(), 0u.toUByte()), typing = false)
        pad(0, 9_000)
        lock(true)
        pad(0, 12_000)
        late()
        assertFalse("only the stick", PcInput.answeredByPc(owner))
        pad(1, 12_000)
        late()
        assertTrue("a button", PcInput.answeredByPc(owner))
        pad(0, 0)
        PcInput.pointerLeft(PC)
    }

    /** The question on the screen closes for the owner's answers, not for a tap a PC made. */
    @Test
    fun `a PC's refused tap leaves the question on the screen`() {
        val asked = askForScreen()
        val question = Robolectric.buildActivity(
            MirrorConsentActivity::class.java,
            MirrorRequests.consentIntent(app, request(), "Studio").putExtra(MirrorRequests.OPENED_UNASKED, true),
        ).setup().get()
        pcTaps()
        assertTrue(tap<MirrorConsentActivity>(asked.answer(R.string.action_allow)).isFinishing)
        ShadowLooper.idleMainLooper()
        assertFalse(question.isFinishing)
    }

    @Test
    fun `a slow answer to Android's own question keeps the yes`() {
        val screen = tap<MirrorConsentActivity>(askForScreen().answer(R.string.action_allow))
        ShadowSystemClock.advanceBy(Duration.ofMillis(ScreenYes.AFTER_MS + 5_000))
        assertTrue(MirrorAsk.mustAsk(app, PC))
        val android = shadowOf(screen).nextStartedActivityForResult
        shadowOf(screen).receiveResult(android.intent, Activity.RESULT_OK, Intent())
        assertFalse(MirrorAsk.mustAsk(app, PC))
    }

    @Test
    fun `a stop for the sound isn't one for the question`() {
        val session = MirrorService::class.java.getDeclaredField("_session").apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        val state = session.get(null) as MutableStateFlow<MirrorSession>
        MirrorRequests.show(app, request(), "Studio")
        assertFalse("no sound plays: the PC gave up", MirrorRequests.isLateStop(PC))
        state.value = MirrorSession(active = true, pcId = PC, soundOnly = true)
        assertTrue(MirrorRequests.isLateStop(PC))
        assertFalse(MirrorRequests.isLateStop("other"))
        ShadowSystemClock.advanceBy(Duration.ofMillis(MirrorService.LATE_STOP_MS))
        assertFalse("later it's meant", MirrorRequests.isLateStop(PC))
        state.value = MirrorSession()
    }

    @Test
    fun `a stop with a number takes away its own question and no newer one`() {
        askForScreen(request().copy(run = 5u))
        MirrorRequests.stopped(app, PC, 4u)
        assertTrue("the PC has asked again since", MirrorRequests.waitsForScreen(PC))
        MirrorRequests.stopped(app, PC, 5u)
        assertFalse(MirrorRequests.waitsForScreen(PC))
        assertTrue(shadowOf(manager).allNotifications.isEmpty())
        assertTrue("the PC knows", refused.isEmpty())

        AppWindowRequests.ask(app, PC, 1u, "Studio", "Maps", {}, 7u) {}
        AppWindowRequests.forget(app, PC, 1u, 6u)
        assertEquals(1, shadowOf(manager).allNotifications.size)
        AppWindowRequests.forget(app, PC, 1u, 7u)
        assertTrue(shadowOf(manager).allNotifications.isEmpty())
    }

    @Test
    fun `a stop also ends Android's own question, but not the one for a newer request`() {
        fun androidAsks(run: ULong): MirrorConsentActivity {
            val screen = tap<MirrorConsentActivity>(askForScreen(request().copy(run = run)).answer(R.string.action_allow))
            assertNotNull(shadowOf(screen).nextStartedActivityForResult)
            return screen
        }
        val screen = androidAsks(5u)
        MirrorRequests.stopped(app, PC, 4u)
        ShadowLooper.idleMainLooper()
        assertFalse("a late stop of the one before", screen.isFinishing)
        MirrorRequests.stopped(app, PC, 5u)
        ShadowLooper.idleMainLooper()
        assertTrue(screen.isFinishing)
    }

    @Test
    fun `a yes is for what the PC asked last, also while the question was up`() {
        val first = request().copy(run = 11u)
        MirrorRequests.show(app, first, "Studio")
        assertEquals(11uL, MirrorRequests.numbered(first).run)
        MirrorRequests.show(app, first.copy(run = 12u), "Studio")
        MirrorRequests.show(app, request(soundOnly = true).copy(run = 13u), "Studio")
        assertEquals(12uL, MirrorRequests.numbered(first).run)
        assertEquals("a PC without numbers", null, MirrorRequests.numbered(request()).run)
        MirrorRequests.dismiss(app, PC)
    }

    @Test
    fun `a request keeps its number up to the yes`() {
        for (number in listOf(null, 1uL, ULong.MAX_VALUE)) {
            val asked = request().copy(run = number)
            assertEquals(asked, MirrorRequest.of(asked.toIntent(Intent())))
        }
    }

    @Test
    fun `another phone's touchpad doesn't answer either`() {
        val asked = askForScreen()
        PcInput.tappedFromTouchpad("tablet")
        assertTrue(tap<MirrorConsentActivity>(asked.answer(R.string.action_always_allow_pc)).isFinishing)
        assertTrue(MirrorAsk.isOn(app, PC))
    }

    @Test
    fun `another phone's touchpad presses nothing on NectarLink's own screens`() {
        val own = Robolectric.buildActivity(Activity::class.java).setup().get()
        val presses = listOf(DeviceInput.Button("left", "click"), DeviceInput.Key("enter", emptyList()), DeviceInput.Text("1"))
        presses.forEach { assertTrue("$it elsewhere", PcInput.takesFromTouchpad(app, it)) }
        PcInput.Screens.onActivityResumed(own)
        presses.forEach { assertFalse("$it", PcInput.takesFromTouchpad(app, it)) }
        assertTrue("taken, and dropped", DeviceControl.handle(app, presses.first()))
        for (harmless in listOf(DeviceInput.Move(1f, 1f), DeviceInput.Button("left", "up"), DeviceInput.Key("win", emptyList()))) {
            assertTrue("$harmless", PcInput.takesFromTouchpad(app, harmless))
        }
        PcInput.Screens.onActivityPaused(own)
    }

    // ---- App windows that are open ----

    private class Still : ElevatedDisplayStream {
        var closed = false
        override val inputStream = java.io.ByteArrayInputStream(ByteArray(0))
        override fun requestKeyframe() = Unit
        override fun resize(width: Int, height: Int, dpi: Int) = Unit
        override fun close() {
            closed = true
        }
    }

    private val appWindows by lazy {
        AppWindows(app, CoroutineScope(Dispatchers.Unconfined), open = { _, _, _ -> error("not here") }, ended = { _, _, _, _ -> }, nameOf = { "Studio" })
    }

    /** Opens window [session] of [pc] as if the helper had, with its first picture gone to the PC. */
    private fun openWindow(session: UInt, pc: String = PC): Still {
        val stream = Still()
        val type = Class.forName(AppWindows::class.java.name + "\$Window")
        val window = type.declaredConstructors.first { it.parameterCount == 10 }
            .apply { isAccessible = true }.newInstance(appWindows, pc, session.toInt(), stream, 100, 200, 300, 200, "maps", 0)
        @Suppress("UNCHECKED_CAST")
        val windows = AppWindows::class.java.getDeclaredField("windows").apply { isAccessible = true }.get(appWindows) as MutableMap<Any, Any>
        windows[pc to session] = window
        AppWindows::class.java.getDeclaredMethod("shown", type).apply { isAccessible = true }.invoke(appWindows, window)
        return stream
    }

    @Test
    fun `Stop and Close all each end all that the PC sees`() {
        ScreenYes.give(PC)
        val window = openWindow(1u)
        val others = openWindow(1u, pc = "other")
        ScreenYes.sees(PC, Sight.SCREEN)
        MirrorService.viewEnds(app, PC, MirrorEndReason.STOPPED_HERE)
        assertTrue("Stop on the mirror closes its app windows", window.closed)
        assertFalse("not another PC's", others.closed)
        assertTrue(MirrorAsk.mustAsk(app, PC))

        ScreenYes.give(PC)
        val again = openWindow(2u)
        AppWindows.CloseReceiver().onReceive(app, Intent())
        assertTrue(again.closed && others.closed)
        assertTrue(MirrorAsk.mustAsk(app, PC))
    }

    private fun mapsWindow(session: UInt) = MirrorOptions(
        maxSize = 1920u, fps = 60u, bitrate = 8_000_000u, audio = false, session = session, app = "maps", stayAwake = false,
        screenOff = false, soundOnly = false, appUser = null, noPrompt = false, notificationKey = null, continueOpen = false,
    )

    /** Opens a window through the helper, which takes long enough for [meanwhile]. */
    private fun openWhile(session: UInt, meanwhile: () -> Unit): Pair<Boolean, Still> {
        val stream = Still()
        appWindows.launch = { _, _, _, _, _ ->
            meanwhile()
            stream
        }
        return appWindows.open(PC, mapsWindow(session), ShareStops.count(PC, Sight.APP_WINDOWS)) to stream
    }

    @Test
    fun `Stop and Close all also end an app window that is just opening`() {
        val stops = listOf(
            { AppWindows.CloseReceiver().onReceive(app, Intent()) },
            { MirrorService.viewEnds(app, PC, MirrorEndReason.STOPPED_HERE) },
        )
        for (stop in stops) {
            ScreenYes.give(PC)
            val (opened, stream) = openWhile(7u, stop)
            assertFalse(opened)
            assertTrue(stream.closed)
            assertFalse("nothing lets the next one in", appWindows.hasOpen(PC))
            assertTrue(MirrorAsk.mustAsk(app, PC))
        }
        // Stop on the mirror leaves those of a PC that needn't ask, also one that is opening.
        MirrorAsk.set(app, PC, false)
        assertTrue(openWhile(8u) { MirrorService.viewEnds(app, PC, MirrorEndReason.STOPPED_HERE) }.first)
        appWindows.closeAll()
    }

    /** Each button ends its own for a PC that needn't ask, as it always has. */
    @Test
    fun `Stop leaves the app windows of a PC that needn't ask`() {
        MirrorAsk.set(app, PC, false)
        val window = openWindow(1u)
        MirrorService.viewEnds(app, PC, MirrorEndReason.STOPPED_HERE)
        assertFalse(window.closed)
        AppWindows.CloseReceiver().onReceive(app, Intent())
        assertTrue(window.closed)
    }

    @Test
    fun `an end that nobody here asked for leaves the app windows and the yes`() {
        ScreenYes.give(PC)
        ScreenYes.sees(PC, Sight.SCREEN)
        val window = openWindow(1u)
        MirrorService.viewEnds(app, PC, MirrorEndReason.STOPPED_BY_VIEWER)
        assertFalse(window.closed)
        assertFalse(MirrorAsk.mustAsk(app, PC))
        // The phone was locked: app windows go on.
        MirrorService.viewEnds(app, PC, MirrorEndReason.CAPTURE_ENDED)
        assertFalse(window.closed)
        appWindows.closeAll()
    }

    @Test
    fun `swiped away, the app windows' sign comes back quietly`() {
        fun sign() = shadowOf(manager).allNotifications.single()
        openWindow(1u, pc = "first-today")
        assertFalse("the day's first", sign().group == NotificationCompat.GROUP_KEY_SILENT)
        for (session in 2u..4u) {
            manager.cancelAll()
            openWindow(session, pc = "first-today")
            assertEquals(NotificationCompat.GROUP_KEY_SILENT, sign().group)
        }
        appWindows.closeAll()
        assertTrue(shadowOf(manager).allNotifications.isEmpty())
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
