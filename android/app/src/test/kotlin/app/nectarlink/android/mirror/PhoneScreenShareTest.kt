// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.Manifest
import android.app.AlertDialog
import android.app.Application
import android.app.NotificationManager
import android.media.projection.MediaProjectionManager
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PhoneScreenAsk
import app.nectarlink.core.PhoneScreenQuestion
import app.nectarlink.core.PhoneScreenStop
import app.nectarlink.core.TouchPhase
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
import org.robolectric.shadows.ShadowSystemClock
import java.io.File
import java.time.Duration

/** Another phone asks for this one's screen (#1775): what gets to a yes, and what doesn't. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneScreenShareTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val answers = mutableListOf<Pair<Long, Boolean>>()
    private val ends = mutableListOf<Pair<Long?, PhoneScreenStop>>()
    private var counts = true
    private val before = PhoneScreenShare.link

    @Before
    fun aPhoneThatMayBeAsked() {
        hours++
        ShadowSystemClock.advanceBy(Duration.ofHours(hours))
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS, Manifest.permission.HIDE_OVERLAY_WINDOWS)
        PhoneScreenShare.link = {
            PhoneScreenShare.Link(
                answer = { ask, yes -> answers += ask to yes; counts },
                end = { ask, why -> ends += ask to why; ask?.let { PhoneScreenShare.over(app, it) } },
            )
        }
    }

    @After
    fun over() {
        PhoneScreenShare.state.value.let { it.question ?: it.shown }?.let { PhoneScreenShare.over(app, it.ask) }
        PhoneScreenShare.link = before
    }

    private fun ask(number: Long = 7, canUse: Boolean = true) =
        PhoneScreenShare.ask(app, "tablet", "Tab S9", PhoneScreenQuestion(number.toULong(), 1920u, 60u, 8_000_000u), canUse)

    private fun notifications() = shadowOf(manager).allNotifications

    private fun open(allow: Boolean, number: Long = 7) =
        Robolectric.buildActivity(PhoneScreenAskActivity::class.java, PhoneScreenAskActivity.intent(app, number, allow)).setup()

    /** Android's own capture prompt was opened by the question's screen. */
    private fun androidAsks(activity: PhoneScreenAskActivity): Boolean {
        val capture = app.getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent()
        val next = shadowOf(activity).peekNextStartedActivityForResult()?.intent ?: return false
        return next.component == capture.component && next.action == capture.action
    }

    @Test
    fun aLockedPhoneOrADarkOneIsLocked() {
        assertFalse(PhoneScreenShare.locked(keyguard = false, interactive = true))
        assertTrue(PhoneScreenShare.locked(keyguard = true, interactive = true))
        assertTrue(PhoneScreenShare.locked(keyguard = false, interactive = false))
        assertTrue(PhoneScreenShare.locked(keyguard = true, interactive = false))
    }

    @Test
    fun askingPutsAQuestionUpAndNothingMore() {
        assertEquals(PhoneScreenAsk.ASKING, ask())
        val question = notifications().single()
        assertEquals("Tab S9 wants to see and use your screen", shadowOf(question).contentTitle)
        assertEquals(listOf("Allow", "Not now"), question.actions.map { it.title.toString() })
        assertTrue("answered on this phone only", question.flags and android.app.Notification.FLAG_LOCAL_ONLY != 0)
        assertTrue(question.actions[0].isAuthenticationRequired)
        assertTrue(answers.isEmpty())
        assertNull("no capture", shadowOf(app).peekNextStartedService())
        assertNull(PhoneScreenShare.state.value.shown)
    }

    @Test
    fun aPhoneThatCantBeTouchedSaysOnlySee() {
        ask(canUse = false)
        assertEquals("Tab S9 wants to see your screen", shadowOf(notifications().single()).contentTitle)
    }

    /** Who sees the screen is always said: where it couldn't be, nobody is asked. */
    @Test
    fun withoutNotificationsNobodyIsAsked() {
        shadowOf(manager).setNotificationsEnabled(false)
        assertEquals(PhoneScreenAsk.CANT_ASK, ask())
        shadowOf(manager).setNotificationsEnabled(true)
        PhoneScreenShare.createChannels(app)
        manager.deleteNotificationChannel("phone_screen")
        manager.createNotificationChannel(
            android.app.NotificationChannel("phone_screen", "off", NotificationManager.IMPORTANCE_NONE),
        )
        assertEquals("its sign is turned off", PhoneScreenAsk.CANT_ASK, ask())
        assertNull(PhoneScreenShare.state.value.question)
        assertTrue(notifications().isEmpty())
        manager.deleteNotificationChannel("phone_screen")
    }

    @Test
    fun openingTheQuestionAsksAndAllowGoesToAndroid() {
        ask()
        val activity = open(allow = false).get()
        val dialog = org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog()
        assertNotNull(dialog)
        assertTrue("no yes from opening it", answers.isEmpty())
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).performClick()
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertEquals(listOf(7L to true), answers)
        assertTrue(androidAsks(activity))
    }

    @Test
    fun notNowIsANo() {
        ask()
        open(allow = false)
        org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog().getButton(AlertDialog.BUTTON_NEGATIVE).performClick()
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertEquals(listOf(7L to PhoneScreenStop.REFUSED), ends.toList())
        assertTrue(answers.isEmpty())
        assertTrue("the question is gone", notifications().isEmpty())
    }

    @Test
    fun theNotificationsNotNowIsANoToo() {
        ask()
        shadowOf(notifications().single().actions[1].actionIntent).let { assertTrue(it.isBroadcast) }
        PhoneScreenShare.Receiver().onReceive(app, shadowOf(notifications().single().actions[1].actionIntent).savedIntent)
        assertEquals(listOf(7L to PhoneScreenStop.REFUSED), ends.toList())
    }

    /** Elevated lets Android's prompt be skipped (`PROJECT_MEDIA`). Ours isn't. */
    @Test
    fun aWaivedAndroidPromptDoesntSkipTheQuestion() {
        val ops = app.getSystemService(android.app.AppOpsManager::class.java)
        shadowOf(ops).setMode("android:project_media", android.os.Process.myUid(), app.packageName, android.app.AppOpsManager.MODE_ALLOWED)
        ask()
        assertTrue(answers.isEmpty())
        val activity = open(allow = false).get()
        assertTrue(answers.isEmpty())
        assertFalse(androidAsks(activity))
    }

    /** The core refuses a yes on a locked phone or for a question that's gone. */
    @Test
    fun aYesTheCoreDoesntTakeLeadsNowhere() {
        counts = false
        ask()
        val activity = open(allow = true).get()
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertEquals(listOf(7L to true), answers)
        assertFalse(androidAsks(activity))
        assertTrue(activity.isFinishing)
    }

    @Test
    fun anAnswerToAnotherQuestionDoesNothing() {
        ask(8)
        val activity = open(allow = true, number = 7).get()
        assertTrue(activity.isFinishing)
        assertTrue(answers.isEmpty())
        assertNotNull(PhoneScreenShare.question(8))
    }

    /** The device that asks could be let in as a touchpad, or another one could tap for it. */
    @Test
    fun aTapFromAnotherDeviceIsntAYes() {
        ask()
        PcInput.tappedFromTouchpad("tablet")
        val activity = open(allow = true).get()
        assertTrue(activity.isFinishing)
        assertTrue(answers.isEmpty())
        assertNotNull("the question stays for the owner", PhoneScreenShare.question(7))
        assertEquals(1, notifications().size)

        open(allow = false)
        PcInput.tappedFromTouchpad("tablet")
        org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog().getButton(AlertDialog.BUTTON_POSITIVE).performClick()
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertTrue(answers.isEmpty())

        ShadowSystemClock.advanceBy(Duration.ofMillis(PcInput.PC_TAP_MS + 100))
        open(allow = true)
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertEquals(listOf(7L to true), answers)
    }

    @Test
    fun aQuestionTakenBackGoesAway() {
        ask()
        val activity = open(allow = false).get()
        PhoneScreenShare.over(app, 7)
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertTrue(activity.isFinishing)
        assertTrue(notifications().isEmpty())
        // An older one's end doesn't touch a newer question.
        ask(9)
        PhoneScreenShare.over(app, 7)
        assertNotNull(PhoneScreenShare.question(9))
    }

    @Test
    fun theSignSaysWhoAndStops() {
        ask()
        val question = PhoneScreenShare.question(7)!!
        PhoneScreenShare.started(app, question)
        val sign = PhoneScreenShare.shownNotification(app, question)
        assertEquals("Tab S9 sees and uses your screen", shadowOf(sign).contentTitle)
        assertEquals(listOf("Stop"), sign.actions.map { it.title.toString() })
        assertTrue(sign.flags and android.app.Notification.FLAG_ONGOING_EVENT != 0)
        assertEquals(NotificationManager.IMPORTANCE_HIGH, manager.getNotificationChannel(sign.channelId).importance)
        // Swiped away, it comes back while the screen is shown.
        manager.cancelAll()
        val again = shadowOf(sign.deleteIntent).savedIntent
        PhoneScreenShare.Receiver().onReceive(app, again)
        assertEquals(1, notifications().size)
        PhoneScreenShare.Receiver().onReceive(app, shadowOf(sign.actions[0].actionIntent).savedIntent)
        assertEquals(listOf(7L to PhoneScreenStop.STOPPED), ends.toList())
        manager.cancelAll()
        PhoneScreenShare.Receiver().onReceive(app, again)
        assertTrue("not once it's over", notifications().isEmpty())
    }

    @Test
    fun aViewersTapsCountOnlyWhileItSeesTheScreen() {
        val tap = MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u)
        val lift = MirrorInputEvent.Touch(TouchPhase.UP, 0.5f, 0.5f, 0u)
        assertFalse(PcInput.takesFromViewer(app, "tablet", tap))
        ask()
        assertFalse("not while it asks", PcInput.takesFromViewer(app, "tablet", tap))
        PhoneScreenShare.started(app, PhoneScreenShare.question(7)!!)
        assertFalse("nor another device", PcInput.takesFromViewer(app, "other", tap))
        assertTrue(PcInput.takesFromViewer(app, "tablet", tap))
        assertTrue("an answer right after it is its own", PcInput.answeredByPc(app))
        PhoneScreenShare.over(app, 7)
        assertTrue("its finger still comes up", PcInput.takesFromViewer(app, "tablet", lift))
        assertFalse(PcInput.takesFromViewer(app, "tablet", tap))
    }

    @Test
    fun aViewerCantTapOnNectarLinksOwnScreens() {
        val tap = MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u)
        ask()
        PhoneScreenShare.started(app, PhoneScreenShare.question(7)!!)
        val own = Robolectric.buildActivity(android.app.Activity::class.java).setup().get()
        PcInput.Screens.onActivityResumed(own)
        try {
            assertFalse(PcInput.takesFromViewer(app, "tablet", tap))
            assertFalse(PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Text("yes")))
            assertTrue("it can leave them", PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Key("home")))
        } finally {
            PcInput.Screens.onActivityPaused(own)
        }
        assertTrue(PcInput.takesFromViewer(app, "tablet", tap))
        PcInput.viewerGone()
    }

    /** The sign on the screen itself, where the user lets NectarLink show over other apps. */
    @Test
    fun theSignOnTheScreenStopsItWithATap() {
        val windows = org.robolectric.shadow.api.Shadow.extract<org.robolectric.shadows.ShadowWindowManagerImpl>(
            app.getSystemService(android.view.WindowManager::class.java),
        )
        var stops = 0
        val sign = ShownSign(app, "Tab S9") { stops++ }
        org.robolectric.shadows.ShadowSettings.setCanDrawOverlays(false)
        sign.show()
        assertTrue("not without that permission", windows.views.isEmpty())
        org.robolectric.shadows.ShadowSettings.setCanDrawOverlays(true)
        sign.show()
        val pill = windows.views.filterIsInstance<android.widget.TextView>().single()
        assertEquals("Tab S9 sees this · Stop", pill.text.toString())
        pill.performClick()
        assertEquals(1, stops)
        sign.hide()
        assertTrue(windows.views.isEmpty())
    }

    /** Always Android's own capture: the helper's display would show no sign and not stop at the lock. */
    @Test
    fun theHelpersCaptureIsNeverUsed() {
        val dir = listOf(File("src/main/kotlin"), File("app/src/main/kotlin"), File("android/app/src/main/kotlin"))
            .first { it.isDirectory }.resolve("app/nectarlink/android/mirror")
        for (name in listOf("PhoneScreenShare.kt", "PhoneScreenAskActivity.kt", "PhoneScreenService.kt")) {
            val code = dir.resolve(name).readLines().filterNot { it.trim().startsWith("*") || it.trim().startsWith("//") }.joinToString("\n")
            for (helper in listOf("elevated.", "Elevated.", "wakeScreen", "ACQUIRE_CAUSES_WAKEUP", "startElevated", "PcAutoStart", "openScreen")) {
                assertFalse("$name uses $helper", helper in code)
            }
        }
        assertTrue("getMediaProjection" in dir.resolve("PhoneScreenService.kt").readText())
    }

    private companion object {
        var hours = 5_000L
    }
}
