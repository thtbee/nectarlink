// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.Manifest
import android.app.AlertDialog
import android.app.Application
import android.app.NotificationManager
import android.media.projection.MediaProjectionManager
import app.nectarlink.android.elevated.DeviceControl
import app.nectarlink.android.elevated.InputServer
import app.nectarlink.android.service.AwakeRenewal
import app.nectarlink.android.service.PowerTileService
import app.nectarlink.android.service.UsbOnlyTileService
import app.nectarlink.core.DeviceInput
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PhoneScreenAsk
import app.nectarlink.core.PhoneScreenLook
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
        assertFalse(PhoneScreenShare.locked(keyguard = false, interactive = true, userInFront = true))
        assertTrue(PhoneScreenShare.locked(keyguard = true, interactive = true, userInFront = true))
        assertTrue(PhoneScreenShare.locked(keyguard = false, interactive = false, userInFront = true))
        assertTrue(PhoneScreenShare.locked(keyguard = true, interactive = false, userInFront = true))
    }

    /** Another of the phone's users has the screen now: it isn't this one's to show. */
    @Test
    fun anotherUserInFrontCountsAsLocked() {
        val users = shadowOf(app.getSystemService(android.os.UserManager::class.java))
        assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))
        users.setUserForeground(false)
        assertEquals(PhoneScreenLook.LOCKED, PhoneScreenShare.look(app))
        users.setUserForeground(true)
    }

    /** The viewer can reach the notification's settings: silent or off, the view doesn't go on. */
    @Test
    fun aSilentSignEndsIt() {
        show()
        assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))
        shadowOf(manager).setNotificationsEnabled(false)
        assertEquals(PhoneScreenLook.NO_SIGN, PhoneScreenShare.look(app))
        shadowOf(manager).setNotificationsEnabled(true)
        assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))
        for (importance in listOf(NotificationManager.IMPORTANCE_LOW, NotificationManager.IMPORTANCE_MIN, NotificationManager.IMPORTANCE_NONE)) {
            manager.deleteNotificationChannel("phone_screen")
            manager.createNotificationChannel(android.app.NotificationChannel("phone_screen", "quiet", importance))
            assertEquals(PhoneScreenLook.NO_SIGN, PhoneScreenShare.look(app))
        }
    }

    /** Nor without the note that stays afterwards. */
    @Test
    fun withoutTheNoteAfterwardsNobodyIsAsked() {
        manager.createNotificationChannel(
            android.app.NotificationChannel("phone_screen_seen", "off", NotificationManager.IMPORTANCE_NONE),
        )
        assertEquals(PhoneScreenAsk.CANT_ASK, ask())
        assertEquals(PhoneScreenLook.NO_SIGN, PhoneScreenShare.look(app))
        assertTrue(notifications().isEmpty())
    }

    /** Asked, allowed, and shown to the tablet. */
    private fun show(canUse: Boolean = true) {
        ask(canUse = canUse)
        PhoneScreenShare.started(app, PhoneScreenShare.question(7)!!)
        PhoneScreenShare.sending(app, 7)
    }

    private fun pass(ms: Long) = ShadowSystemClock.advanceBy(Duration.ofMillis(ms))

    /** To Android the viewer's taps keep the screen on. Here they don't keep the view. */
    @Test
    fun aViewersTouchesDontKeepThePhoneOpen() {
        val stays = 30_000L
        android.provider.Settings.System.putLong(app.contentResolver, android.provider.Settings.System.SCREEN_OFF_TIMEOUT, stays)
        val tap = MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u)
        show()
        repeat(29) {
            assertTrue(PcInput.takesFromViewer(app, "tablet", tap))
            assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))
            pass(1_000)
        }
        // A finger here in between starts it over.
        ViewerTouches.own()
        repeat(29) {
            pass(1_000)
            PcInput.takesFromViewer(app, "tablet", tap)
        }
        assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))
        // The viewer can't give itself more time in Android's settings.
        android.provider.Settings.System.putLong(app.contentResolver, android.provider.Settings.System.SCREEN_OFF_TIMEOUT, 600_000)
        // What a window feels right after the viewer's tap is that tap.
        ViewerTouches.felt(android.os.SystemClock.uptimeMillis())
        pass(2_000)
        assertEquals(PhoneScreenLook.UNTOUCHED, PhoneScreenShare.look(app))
        // A touch with none of the viewer's before it is someone's here.
        ViewerTouches.felt(android.os.SystemClock.uptimeMillis())
        assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))
        PcInput.viewerGone()
    }

    /** With a break as long as the screen stays on, someone here kept it on. Shorter ones don't add up. */
    @Test
    fun aViewersBreaksDontCountUnlessTheScreenWouldHaveGoneOff() {
        val touch = OwnTouch()
        assertFalse("nobody used it from elsewhere", touch.isOver(now = 900_000, staysOnMs = 30_000))
        touch.viewer(1_000_000, 30_000)
        touch.viewer(1_029_000, 30_000)
        assertFalse(touch.isOver(1_029_000, 30_000))
        assertTrue(touch.isOver(1_030_000, 30_000))
        touch.viewer(1_060_000, 30_000)
        assertFalse(touch.isOver(1_060_000, 30_000))
        touch.viewer(1_061_000, 30_000)
        assertTrue(touch.isOver(1_090_000, 30_000))
    }

    /** One touch per screen timeout, with a video that keeps the screen on: that ends too. */
    @Test
    fun aViewersBreaksRunOutUntilSomeoneHereTouchesThePhone() {
        val stays = 30_000L
        val touch = OwnTouch()
        var now = 1_000_000L
        fun wait() { now += stays }
        repeat(OwnTouch.BREAKS) {
            touch.viewer(now, stays)
            assertFalse(touch.isOver(now, stays))
            wait()
        }
        touch.viewer(now, stays)
        assertTrue(touch.isOver(now, stays))
        // Someone here goes on: the breaks count from there.
        touch.own(now)
        assertFalse(touch.isOver(now, stays))
        wait()
        touch.viewer(now, stays)
        assertFalse(touch.isOver(now, stays))
    }

    /** Where the helper can't read the touchscreen our windows are asked, and only there. */
    @Test
    fun theWindowsAreAskedUnlessTheHelperWatches() {
        android.provider.Settings.System.putLong(app.contentResolver, android.provider.Settings.System.SCREEN_OFF_TIMEOUT, 30_000)
        val tap = MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u)
        fun now() = android.os.SystemClock.uptimeMillis()
        fun onlyTheViewerFor30s() {
            PcInput.takesFromViewer(app, "tablet", tap)
            repeat(10) {
                pass(3_000)
                PcInput.takesFromViewer(app, "tablet", tap)
            }
            pass(2_000)
            assertEquals(PhoneScreenLook.UNTOUCHED, PhoneScreenShare.look(app))
        }
        show()
        onlyTheViewerFor30s()
        assertTrue(ViewerTouches.helperSaid(InputServer.WATCHING))
        ViewerTouches.felt(now())
        assertEquals("the helper would have said so", PhoneScreenLook.UNTOUCHED, PhoneScreenShare.look(app))
        assertTrue(ViewerTouches.helperSaid(InputServer.TOUCHED_HERE))
        assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))

        onlyTheViewerFor30s()
        ViewerTouches.helperGone()
        // A touch that waited at the helper is the viewer's when it's played, however late.
        assertTrue(ViewerTouches.helperSaid(InputServer.VIEWER_PLAYS))
        ViewerTouches.felt(now())
        assertEquals(PhoneScreenLook.UNTOUCHED, PhoneScreenShare.look(app))
        pass(2_000)
        ViewerTouches.felt(now())
        assertEquals(PhoneScreenLook.READY, PhoneScreenShare.look(app))
        assertFalse(ViewerTouches.helperSaid("BLOCKED"))
        PcInput.viewerGone()
    }

    /** A PC's app windows may keep the phone awake again after a view, but don't light a locked one. */
    @Test
    fun theEndOfAViewDoesntLightThePhone() {
        fun wakes(): Boolean {
            val lock = org.robolectric.shadows.ShadowPowerManager.getLatestWakeLock()
            assertTrue(lock.isHeld)
            val flags = org.robolectric.util.ReflectionHelpers.getField<Int>(lock, "mFlags")
            return flags and android.os.PowerManager.ACQUIRE_CAUSES_WAKEUP != 0
        }
        StreamPower.set(app, StreamPower.APPS, streaming = true, stayAwake = true)
        assertTrue(wakes())
        StreamPower.set(app, "phone_screen", streaming = true, needsPanelOn = true, mayLock = true)
        StreamPower.set(app, "phone_screen", streaming = false)
        assertFalse(wakes())
        // A stream that starts afterwards lights it as ever.
        StreamPower.set(app, StreamPower.SCREEN, streaming = true, stayAwake = true)
        assertTrue(wakes())
        StreamPower.set(app, StreamPower.SCREEN, streaming = false)
        StreamPower.set(app, StreamPower.APPS, streaming = false)
    }

    /** One device sees, another one with its touchpad allowed could tap for it. */
    @Test
    fun everyTouchpadRestsWhileTheScreenIsShown() {
        val click = DeviceInput.Button("left", "click")
        val move = DeviceInput.Move(3f, 3f)
        fun rests(input: DeviceInput) = DeviceControl.handle(app, input)
        // Without Elevated an input that's tried comes back undone; one that rests isn't tried.
        assertFalse(rests(click) || rests(move))
        ask()
        assertFalse("a question alone shows nothing", rests(move))
        PhoneScreenShare.started(app, PhoneScreenShare.question(7)!!)
        PhoneScreenShare.sending(app, 7)
        assertTrue(rests(click) && rests(move))
        PhoneScreenShare.over(app, 7)
        assertFalse(rests(click))
    }

    @Test
    fun nothingKeepsTheScreenOnForAView() {
        val power = app.getSystemService(android.os.PowerManager::class.java)
        fun lit() = shadowOf(power).let { org.robolectric.shadows.ShadowPowerManager.getLatestWakeLock() }
            ?.takeIf { shadowOf(it).tag == "nectarlink:mirror" }?.isHeld == true
        // A PC's app window that keeps the phone awake, alone and then beside a view.
        StreamPower.set(app, StreamPower.APPS, streaming = true, stayAwake = true)
        assertTrue(lit())
        StreamPower.set(app, "phone_screen", streaming = true, needsPanelOn = true, mayLock = true)
        assertFalse(lit())
        // Nor once the picture has gone out for a while, which renews what holds the phone awake.
        pass(AwakeRenewal.EVERY_MS)
        StreamPower.used(app)
        assertFalse(lit())
        StreamPower.set(app, "phone_screen", streaming = false)
        StreamPower.set(app, StreamPower.APPS, streaming = false)
        val code = sources().getValue("PhoneScreenService.kt")
        for (lock in listOf("newWakeLock", "KEEP_SCREEN_ON", "stayAwake")) assertFalse(lock, lock in code)
        assertTrue("mayLock = true" in code)
    }

    /** What the question said holds for the whole view, whatever came on since. */
    @Test
    fun onlySeeingStaysOnlySeeing() {
        show(canUse = false)
        for (input in listOf(MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u), MirrorInputEvent.Text("a"), MirrorInputEvent.Key("back"))) {
            assertFalse("$input", PcInput.takesFromViewer(app, "tablet", input))
        }
    }

    @Test
    fun theSignComesUpAgainAfterAMinuteAndThenEveryTen() {
        val main = android.os.Handler(android.os.Looper.getMainLooper())
        fun wait(ms: Long) = shadowOf(android.os.Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))
        var times = 0
        val reminders = Reminders(main) { times++ }
        reminders.start()
        wait(59_000)
        assertEquals(0, times)
        wait(1_000)
        assertEquals(1, times)
        wait(20 * 60_000L)
        assertEquals(3, times)
        reminders.stop()
        wait(20 * 60_000L)
        assertEquals(3, times)

        show()
        val question = PhoneScreenShare.state.value.shown!!
        val once = android.app.Notification.FLAG_ONLY_ALERT_ONCE
        assertTrue(PhoneScreenShare.shownNotification(app, question).flags and once != 0)
        PhoneScreenShare.remind(app, question)
        assertEquals("it buzzes and comes up", 0, shadowOf(manager).getNotification(PhoneScreenShare.SHOWN_ID).flags and once)
        PhoneScreenShare.over(app, 7)
        manager.cancelAll()
        PhoneScreenShare.remind(app, question)
        assertTrue("not once it's over", notifications().isEmpty())
    }

    /** Whoever has the phone afterwards learns of it, and can end the asking. */
    @Test
    fun afterwardsItSaysWhoSawTheScreen() {
        val stopped = mutableListOf<String>()
        PhoneScreenShare.link = { PhoneScreenShare.Link(answer = { _, _ -> true }, end = { _, _ -> }, never = { stopped += it }) }
        ask()
        PhoneScreenShare.over(app, 7)
        assertTrue("a question alone showed nothing", notifications().isEmpty())

        show()
        PhoneScreenShare.over(app, 7)
        assertEquals("Your screen was seen by Tab S9", shadowOf(notifications().single()).contentTitle)
        manager.cancelAll()

        show()
        PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Key("home"))
        PhoneScreenShare.over(app, 7)
        val note = notifications().single()
        assertEquals("Your screen was seen and used by Tab S9", shadowOf(note).contentTitle)
        assertEquals(0, note.flags and android.app.Notification.FLAG_ONGOING_EVENT)
        assertTrue(manager.getNotificationChannel(note.channelId).importance >= NotificationManager.IMPORTANCE_DEFAULT)
        val never = note.actions.single()
        assertEquals("Don't let it ask again", never.title.toString())
        PhoneScreenShare.Receiver().onReceive(app, shadowOf(never.actionIntent).savedIntent)
        assertEquals(listOf("tablet"), stopped)
        assertTrue(notifications().isEmpty())

        // The app started anew counts its questions from the beginning: the first note stays.
        val clock = PhoneScreenShare.clock
        var time = 1_800_000_000_000L
        PhoneScreenShare.clock = { time }
        try {
            repeat(2) {
                show()
                time += 60_000
                PhoneScreenShare.over(app, 7)
            }
        } finally {
            PhoneScreenShare.clock = clock
        }
        assertEquals(2, notifications().size)
        PhoneScreenShare.Receiver().onReceive(app, shadowOf(notifications().last().actions.single().actionIntent).savedIntent)
        assertEquals("only its own note goes", 1, notifications().size)

        val from = 1_800_000_000_000L
        val seen = PhoneScreenShare.seenNotification(app, PhoneScreenShare.Question(9, "tablet", "Tab S9", true, 0, 0, 0), true, from, from + 29 * 60_000)
        fun time(at: Long) = android.text.format.DateUtils.formatDateTime(app, at, android.text.format.DateUtils.FORMAT_SHOW_TIME)
        assertEquals("From ${time(from)} to ${time(from + 29 * 60_000)}", shadowOf(seen).contentText)
    }

    /** Allowed, but its stream never opened: nobody saw anything, now or at the next start. */
    @Test
    fun aViewThatNeverSentAnythingIsntToldAbout() {
        ask()
        PhoneScreenShare.started(app, PhoneScreenShare.question(7)!!)
        PhoneScreenShare.look(app)
        val prefs = app.getSharedPreferences("phone_screen", android.content.Context.MODE_PRIVATE)
        assertTrue("nothing is written down", prefs.all.isEmpty())
        PhoneScreenShare.over(app, 7)
        assertTrue(notifications().isEmpty())
        // A stream that opened too late, for a view that's over.
        PhoneScreenShare.sending(app, 7)
        assertTrue(prefs.all.isEmpty())
        assertFalse(PhoneScreenShare.state.value.sent)
    }

    /** Android's own Stop ends the app at once: the next start says who saw the screen, and until about when. */
    @Test
    fun aViewTheAppDiedInIsToldAtTheNextStart() {
        val clock = PhoneScreenShare.clock
        val from = 1_800_000_000_000L
        var time = from
        PhoneScreenShare.clock = { time }
        try {
            PhoneScreenShare.tellMissed(app)
            assertTrue("nobody saw it", notifications().isEmpty())
            show()
            PhoneScreenShare.tellMissed(app)
            assertTrue("it still goes on", notifications().isEmpty())
            time += 20 * 60_000
            PhoneScreenShare.look(app)
            time += 5_000
            PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Key("home"))
            PhoneScreenShare.look(app)
            val until = time
            // What the app that died left behind, as the one after it finds it.
            val prefs = app.getSharedPreferences("phone_screen", android.content.Context.MODE_PRIVATE)
            val left = prefs.all
            PhoneScreenShare.over(app, 7)
            manager.cancelAll()
            assertTrue("it was told", prefs.all.isEmpty())
            prefs.edit().apply {
                left.forEach { (key, value) ->
                    when (value) {
                        is String -> putString(key, value)
                        is Boolean -> putBoolean(key, value)
                        is Long -> putLong(key, value)
                    }
                }
            }.commit()

            time += 3 * 3_600_000
            PhoneScreenShare.tellMissed(app)
            val note = shadowOf(notifications().single())
            fun at(at: Long) = android.text.format.DateUtils.formatDateTime(app, at, android.text.format.DateUtils.FORMAT_SHOW_TIME)
            assertEquals("Your screen was seen and used by Tab S9", note.contentTitle)
            assertEquals("From ${at(from)} to ${at(until)}", note.contentText)
            manager.cancelAll()
            PhoneScreenShare.tellMissed(app)
            assertTrue("once", notifications().isEmpty())
        } finally {
            PhoneScreenShare.clock = clock
        }
    }

    /** Quitting takes NectarLink's notifications along, but not who saw the screen. */
    @Test
    fun quittingLeavesTheNote() {
        show()
        PhoneScreenShare.over(app, 7)
        ask(number = 8)
        assertEquals(2, notifications().size)
        PhoneScreenShare.clearOthers(manager)
        assertEquals("Your screen was seen by Tab S9", shadowOf(notifications().single()).contentTitle)
    }

    /** The quick settings are open to a viewer, NectarLink's tiles there aren't. */
    @Test
    fun aViewersTapOnATileDoesNothing() {
        // Past the check, a tile needs the whole app, which isn't here.
        fun passes(tile: Class<out android.service.quicksettings.TileService>) =
            runCatching { Robolectric.buildService(tile).create().get().onClick() }.isFailure
        val tiles = listOf(
            PowerTileService::class.java,
            UsbOnlyTileService::class.java,
        )
        show()
        for (tile in tiles) {
            PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u))
            PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Touch(TouchPhase.UP, 0.5f, 0.5f, 0u))
            assertFalse(tile.simpleName, passes(tile))
        }
        pass(10_000)
        for (tile in tiles) assertTrue("${tile.simpleName}, tapped here", passes(tile))
    }

    /** The other device chooses its name, and could push what matters off the line. */
    @Test
    fun aNameIsCutShortAndHasTheModel() {
        assertEquals("Tab S9", PhoneScreenShare.calledHere("Tab S9", null))
        assertEquals("Mum's phone (SM-X710)", PhoneScreenShare.calledHere("Mum's phone", "SM-X710"))
        assertEquals("Galaxy SM-X710", PhoneScreenShare.calledHere("Galaxy SM-X710", "SM-X710"))
        assertEquals("a".repeat(24) + "… (SM-X710)", PhoneScreenShare.calledHere("a".repeat(64), "SM-X710"))
        assertEquals("😀".repeat(24) + "…", PhoneScreenShare.calledHere("😀".repeat(40), null))
        assertEquals("SM-X710", PhoneScreenShare.calledHere(" ", "SM-X710"))
    }

    /** Before Android 15 a small icon is all Android shows: the question offers our sign on the screen. */
    @Test
    @Config(sdk = [34])
    fun theQuestionOffersTheSignWhereAndroidsIsSmall() {
        org.robolectric.shadows.ShadowSettings.setCanDrawOverlays(false)
        ask()
        val question = PhoneScreenShare.question(7)!!
        assertTrue(PhoneScreenShare.offersSign(app, question))
        val activity = open(allow = false).get()
        val offer = org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog().getButton(AlertDialog.BUTTON_NEUTRAL)
        assertEquals("Show a sign on the screen", offer.text.toString())
        offer.performClick()
        shadowOf(android.os.Looper.getMainLooper()).idle()
        assertEquals(android.provider.Settings.ACTION_MANAGE_OVERLAY_PERMISSION, shadowOf(activity).nextStartedActivity.action)
        assertTrue("that's no answer", answers.isEmpty() && ends.isEmpty())
        assertNotNull(PhoneScreenShare.question(7))
        org.robolectric.shadows.ShadowSettings.setCanDrawOverlays(true)
        assertFalse(PhoneScreenShare.offersSign(app, question))
    }

    private fun sources(): Map<String, String> {
        val dir = listOf(File("src/main/kotlin"), File("app/src/main/kotlin"), File("android/app/src/main/kotlin"))
            .first { it.isDirectory }.resolve("app/nectarlink/android/mirror")
        return listOf("PhoneScreenShare.kt", "PhoneScreenAskActivity.kt", "PhoneScreenService.kt").associateWith { name ->
            dir.resolve(name).readLines().filterNot { it.trim().startsWith("*") || it.trim().startsWith("//") }.joinToString("\n")
        }
    }

    @Test
    fun askingPutsAQuestionUpAndNothingMore() {
        assertEquals(PhoneScreenAsk.ASKING, ask())
        val question = notifications().single()
        assertEquals("Let your screen be seen and used by Tab S9?", shadowOf(question).contentTitle)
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
        assertEquals("Let your screen be seen by Tab S9?", shadowOf(notifications().single()).contentTitle)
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

    /** A tap meant for what was there before the question came up isn't a yes. */
    @Test
    fun allowTakesNoTapAtFirst() {
        ask()
        open(allow = false)
        val dialog = org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog()
        assertFalse(dialog.getButton(AlertDialog.BUTTON_POSITIVE).isEnabled)
        assertTrue(dialog.getButton(AlertDialog.BUTTON_NEGATIVE).isEnabled)
        shadowOf(android.os.Looper.getMainLooper()).idleFor(Duration.ofMillis(MirrorRequests.YES_AFTER_MS))
        assertTrue(dialog.getButton(AlertDialog.BUTTON_POSITIVE).isEnabled)
    }

    /** The notification's taps open this question, whatever older one is still there. */
    @Test
    fun eachQuestionOpensItsOwnScreen() {
        fun opened(number: Long): android.content.Intent {
            ask(number)
            return shadowOf(notifications().single().contentIntent).savedIntent
        }
        val first = opened(7)
        val second = opened(8)
        assertFalse(first.filterEquals(second))
        assertTrue(second.flags and android.content.Intent.FLAG_ACTIVITY_MULTIPLE_TASK != 0)
    }

    private fun fromPc(soundOnly: Boolean = false) = MirrorRequest("pc", 1920, 60, 8_000_000, audio = soundOnly, soundOnly = soundOnly)

    /** A PC asked before the tablet did, and is allowed while the tablet sees the screen. */
    @Test
    fun aPcsOlderQuestionDoesntLetItInBesideAViewer() {
        val refused = mutableListOf<String>()
        val tellPc = MirrorConsentActivity.onRefused
        MirrorConsentActivity.onRefused = { _, pc -> refused += pc }
        try {
            ask()
            assertFalse("only asked so far", MirrorService.busyForAnother(app, fromPc()))
            PhoneScreenShare.started(app, PhoneScreenShare.question(7)!!)
            PhoneScreenShare.sending(app, 7)
            assertTrue(MirrorService.busyForAnother(app, fromPc()))
            assertEquals(listOf("pc"), refused.toList())
            assertTrue("Android captures one thing at a time", MirrorService.busyForAnother(app, fromPc(soundOnly = true)))
        } finally {
            MirrorConsentActivity.onRefused = tellPc
        }
    }

    /** And the other way round: a PC sees the screen by the time the tablet is allowed. */
    @Test
    fun aViewerIsntLetInBesideAPc() {
        ask()
        val question = PhoneScreenShare.question(7)!!
        val session = MirrorService::class.java.getDeclaredField("_session").apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        val state = session.get(null) as kotlinx.coroutines.flow.MutableStateFlow<MirrorSession>
        state.value = MirrorSession(active = true, pcId = "pc")
        try {
            PhoneScreenService.start(app, question, android.app.Activity.RESULT_OK, android.content.Intent())
            assertEquals(listOf(7L to PhoneScreenStop.FAILED), ends.toList())
            assertNull(shadowOf(app).nextStartedService)
        } finally {
            state.value = MirrorSession()
        }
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
        assertEquals("Your screen is seen and used by Tab S9", shadowOf(sign).contentTitle)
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
        PhoneScreenShare.sending(app, 7)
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
        PhoneScreenShare.sending(app, 7)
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
        assertEquals("Seen by Tab S9 · Stop", pill.text.toString())
        pill.performClick()
        assertEquals(1, stops)
        sign.hide()
        assertTrue(windows.views.isEmpty())
    }

    /** Always Android's own capture: the helper's display would show no sign and not stop at the lock. */
    @Test
    fun theHelpersCaptureIsNeverUsed() {
        val sources = sources()
        for ((name, code) in sources) {
            for (helper in listOf("elevated.", "Elevated.", "wakeScreen", "ACQUIRE_CAUSES_WAKEUP", "startElevated", "PcAutoStart", "openScreen")) {
                assertFalse("$name uses $helper", helper in code)
            }
        }
        assertTrue("getMediaProjection" in sources.getValue("PhoneScreenService.kt"))
    }

    private companion object {
        var hours = 5_000L
    }
}
