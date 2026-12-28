// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.os.Looper
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.PhoneScreenQuestion
import app.nectarlink.core.TouchPhase
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

/** A phone that sees this one's screen doesn't install apps or give them permissions here. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class GuardedScreensTest {
    private val app = RuntimeEnvironment.getApplication()
    private val instance = InputService::class.java.getDeclaredField("instance").apply { isAccessible = true }
    private val service = Robolectric.buildService(InputService::class.java).get()

    @Before
    fun aTabletUsesThePhoneThroughAssist() {
        shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        instance.set(null, service)
        PhoneScreenShare.ask(app, "tablet", "Tab S9", PhoneScreenQuestion(7u, 1920u, 60u, 8_000_000u), canUse = true)
        PhoneScreenShare.started(app, PhoneScreenShare.question(7)!!)
        inFront("com.example.notes")
    }

    @After
    fun itLeaves() {
        PhoneScreenShare.over(app, 7)
        PcInput.liftFingers()
        shadowOf(Looper.getMainLooper()).idle()
        instance.set(null, null)
        // The next test's clock starts over: this one's last tap would look recent to it.
        PcInput::class.java.getDeclaredField("lastTapMs").apply { isAccessible = true }.setLong(PcInput, 0L)
    }

    private fun inFront(vararg packages: String) {
        shadowOf(service).setWindows(
            packages.map { pkg ->
                AccessibilityWindowInfo.obtain().also { window ->
                    shadowOf(window).setType(AccessibilityWindowInfo.TYPE_APPLICATION)
                    shadowOf(window).setRoot(AccessibilityNodeInfo.obtain().apply { packageName = pkg })
                }
            },
        )
    }

    private fun touch(action: TouchPhase): Boolean {
        val input = MirrorInputEvent.Touch(action, 0.5f, 0.5f, 0u.toUByte())
        return PcInput.takesFromViewer(app, "tablet", input).also {
            if (it) InputService.handle(input)
            shadowOf(Looper.getMainLooper()).idle()
        }
    }

    private fun gestures() = shadowOf(service).gesturesDispatched.size

    @Test
    fun aViewerTapsElsewhere() {
        assertTrue(touch(TouchPhase.DOWN) && touch(TouchPhase.UP))
        assertEquals(1, gestures())
    }

    @Test
    fun aViewerDoesntTapOrTypeInTheInstaller() {
        for (pkg in listOf("com.google.android.packageinstaller", "com.android.permissioncontroller")) {
            inFront(pkg)
            assertFalse(pkg, touch(TouchPhase.DOWN))
            assertFalse(pkg, PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Key("enter")))
            assertFalse(pkg, PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Text(" ")))
            assertTrue("it can leave", PcInput.takesFromViewer(app, "tablet", MirrorInputEvent.Key("back")))
        }
        // In one half of the screen, too.
        inFront("com.example.notes", "com.google.android.packageinstaller")
        assertFalse(touch(TouchPhase.DOWN))
        assertEquals(0, gestures())
    }

    /** Assist plays a tap once the finger lifts: the installer may have come up since. */
    @Test
    fun aTapBegunBeforeItCameUpIsntPlayedOnIt() {
        assertTrue(touch(TouchPhase.DOWN))
        inFront("com.google.android.packageinstaller")
        touch(TouchPhase.UP)
        assertEquals(0, gestures())
    }

    @Test
    fun permissionPagesAreGuardedAndTheRestOfSettingsIsnt() {
        val settings = "com.android.settings"
        for (page in listOf(
            "$settings.Settings\$AppDrawOverlaySettingsActivity",
            "$settings.Settings\$ManageAppExternalSourcesActivity",
            "$settings.Settings\$ManageExternalSourcesActivity",
            "$settings.Settings\$UsageAccessSettingsActivity",
            "$settings.Settings\$NotificationAccessSettingsActivity",
            "$settings.Settings\$AccessibilityDetailsSettingsActivity",
            "$settings.Settings\$AppManageExternalStorageActivity",
            "$settings.applications.specialaccess.deviceadmin.DeviceAdminAdd",
        )) assertTrue(page, GuardedScreens.guards(settings, page))
        for (page in listOf(
            "$settings.Settings",
            "$settings.Settings\$WifiSettingsActivity",
            "$settings.Settings\$DisplaySettingsActivity",
            "$settings.SubSettings",
            null,
        )) assertFalse("$page", GuardedScreens.guards(settings, page))
        assertTrue(GuardedScreens.guards("com.android.systemui", "com.android.systemui.mediaprojection.permission.MediaProjectionPermissionActivity"))
        assertTrue(GuardedScreens.guards("com.android.systemui", "com.android.systemui.usb.UsbDebuggingActivity"))
        assertFalse(GuardedScreens.guards("com.android.systemui", "android.widget.FrameLayout"))
        // An app of any name isn't Android's.
        assertFalse(GuardedScreens.guards("com.example.notes", "com.example.notes.PermissionActivity"))
        assertFalse(GuardedScreens.guards(null, null))
    }

    /** The helper reads the lines it's sent: which of them press or type something. */
    @Test
    fun theHelperLooksBeforeWhatPressesOrTypes() {
        for (line in listOf("D 5.0 6.0", "MT 1 D 5.0 6.0", "K 66", "K 279", "T a", "B dGV4dA==")) assertTrue(line, GuardedScreens.matters(line))
        for (line in listOf("M 5.0 6.0", "U 5.0 6.0", "MT 1 U 5.0 6.0", "MT 1 M 5.0 6.0", "K 4", "K 3", "K 187")) {
            assertFalse(line, GuardedScreens.matters(line))
        }
    }
}
