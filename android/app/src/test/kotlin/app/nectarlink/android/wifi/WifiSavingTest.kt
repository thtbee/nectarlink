// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wifi

import android.app.Activity
import android.app.AlertDialog
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.net.wifi.WifiNetworkSuggestion
import android.os.Looper
import android.provider.Settings
import app.nectarlink.android.R
import app.nectarlink.android.mirror.PcInput
import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiOffer
import app.nectarlink.core.WifiOutcome
import app.nectarlink.core.WifiSecurity
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowAlertDialog

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class WifiSavingTest {
    private val app: Application get() = RuntimeEnvironment.getApplication()

    private fun network(security: WifiSecurity, ssid: ByteArray = "Cafe".toByteArray()) = WifiNetwork(
        ssid, "Cafe", security, false,
        if (security == WifiSecurity.PSK || security == WifiSecurity.SAE) "correct horse" else null,
    )

    /** A window for saving networks, which Robolectric's phone has none of: Android's own, or another app's. */
    private fun withWindow(system: Boolean = true) {
        val window = ComponentName(if (system) "com.android.settings" else "com.example.wifi", "AddNetworks")
        shadowOf(app.packageManager).installPackage(
            PackageInfo().apply {
                packageName = window.packageName
                applicationInfo = ApplicationInfo().apply {
                    packageName = window.packageName
                    flags = ApplicationInfo.FLAG_INSTALLED or if (system) ApplicationInfo.FLAG_SYSTEM else 0
                }
            },
        )
        shadowOf(app.packageManager).addOrUpdateActivity(
            ActivityInfo().apply {
                packageName = window.packageName
                name = window.className
                exported = true
            },
        )
        shadowOf(app.packageManager).addIntentFilterForActivity(
            window,
            IntentFilter(Settings.ACTION_WIFI_ADD_NETWORKS).apply { addCategory(Intent.CATEGORY_DEFAULT) },
        )
    }

    @Test
    fun androidsWindowGetsTheOneNetwork() {
        assertNull("no window here", WifiSaving.intent(app, network(WifiSecurity.PSK)))
        withWindow()
        for (security in WifiSecurity.entries) {
            val intent = WifiSaving.intent(app, network(security))
            assertNotNull("$security", intent)
            @Suppress("DEPRECATION")
            val list = intent!!.getParcelableArrayListExtra<WifiNetworkSuggestion>(Settings.EXTRA_WIFI_NETWORK_LIST)
            assertEquals("$security", 1, list?.size)
        }
    }

    @Test
    fun thePasswordGoesOnlyToTheSystemsOwnWindow() {
        withWindow(system = false)
        assertNull("another app's window isn't one", WifiSaving.intent(app, network(WifiSecurity.PSK)))
        withWindow()
        val intent = WifiSaving.intent(app, network(WifiSecurity.PSK))
        assertEquals("com.android.settings", intent?.component?.packageName)
    }

    @Test
    fun aNotificationThatCantShowSaysSoAndOneOffersAnswersArentTheNexts() {
        val offer = WifiOffer("a1", "Cafe", WifiSecurity.PSK, hidden = true)
        val manager = app.getSystemService(NotificationManager::class.java)
        shadowOf(manager).setNotificationsEnabled(false)
        assertFalse(WifiOffers.show(app, "pc", "Desk", offer))
        shadowOf(manager).setNotificationsEnabled(true)
        shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        assertTrue(WifiOffers.show(app, "pc", "Desk", offer))
        val first = shadowOf(manager).allNotifications.single()
        val hidden = app.getString(R.string.wifi_hidden)
        assertTrue(first.extras.getCharSequence(Notification.EXTRA_TEXT).toString().endsWith(hidden))
        assertTrue(WifiOffers.show(app, "pc", "Desk", offer.copy(id = "a2", hidden = false)))
        val second = shadowOf(manager).allNotifications.single()
        assertFalse(hidden in second.extras.getCharSequence(Notification.EXTRA_TEXT).toString())
        // A tap meant for the first still names the first.
        fun offerOf(notification: Notification) =
            shadowOf(notification.contentIntent).savedIntent.getStringExtra(WifiOffers.EXTRA_OFFER)
        assertEquals("a1", offerOf(first))
        assertEquals("a2", offerOf(second))
    }

    private fun afterAPcsTap(answer: () -> Unit) {
        try {
            PcInput.pointerEntered("pc")
            PcInput.buttons(app, "pc", 1)
            PcInput.buttons(app, "pc", 0)
            answer()
        } finally {
            PcInput.pointerLeft("pc")
            PcInput.stopPointer()
            // Kept in memory for the process, with a clock that starts over for each test.
            PcInput::class.java.getDeclaredField("lastTapMs").apply { isAccessible = true }.setLong(PcInput, 0L)
        }
    }

    @Test
    fun aPcsOwnTapLeavesTheQuestionAndOneThatsOverGoes() {
        val manager = shadowOf(app.getSystemService(NotificationManager::class.java))
        shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        WifiSharing.offered("pc", offer)
        assertTrue(WifiOffers.show(app, "pc", "Desk", offer))
        val question = manager.allNotifications.single()
        assertEquals("a tap alone doesn't remove it", 0, question.flags and Notification.FLAG_AUTO_CANCEL)
        fun tap() = Robolectric.buildActivity(WifiSaveActivity::class.java, shadowOf(question.contentIntent).savedIntent).create()
        afterAPcsTap {
            tap()
            assertEquals(1, manager.allNotifications.size)
            assertNotNull("still there to answer", WifiSharing.takeOffer("pc", "a1"))
        }
        tap()
        assertTrue(manager.allNotifications.isEmpty())
    }

    private val offer = WifiOffer("a1", "Cafe", WifiSecurity.PSK, hidden = false)
    private val told = mutableListOf<WifiOutcome>()
    private val tellPc = WifiSaveActivity.tellPc

    @After
    fun forget() {
        WifiSaveActivity.tellPc = tellPc
        listOf("a1", "a2").forEach { WifiSharing.takeOffer("pc", it) }
    }

    /** The question that opens by itself in the open app, about [offer]. */
    private fun asked(offer: WifiOffer = this.offer): ActivityController<WifiSaveActivity> {
        WifiSaveActivity.tellPc = { _, _, _, outcome -> told += outcome }
        WifiSharing.offered("pc", offer)
        assertTrue(WifiOffers.openQuestion(app, "pc", "Desk", offer))
        return Robolectric.buildActivity(WifiSaveActivity::class.java, shadowOf(app).nextStartedActivity).setup()
    }

    private fun idle() = shadowOf(Looper.getMainLooper()).idle()
    private val question get() = ShadowAlertDialog.getLatestAlertDialog()

    @Test
    fun withoutNotificationsTheOpenAppAsksFirst() {
        val screen = asked()
        assertTrue(question.isShowing)
        assertEquals(app.getString(R.string.wifi_offer_title, apart("Desk"), apart("Cafe")), shadowOf(question).title.toString())
        assertFalse("a touch meant for the app is no answer", shadowOf(question).isCancelableOnTouchOutside)
        assertTrue("not taken before the answer", WifiSharing.waits("pc"))
        question.getButton(AlertDialog.BUTTON_NEGATIVE).performClick()
        idle()
        assertEquals(listOf(WifiOutcome.DECLINED), told)
        assertTrue(screen.get().isFinishing && !WifiSharing.waits("pc"))
    }

    @Test
    fun backIsANoToo() {
        val screen = asked()
        question.cancel()
        idle()
        assertEquals(listOf(WifiOutcome.DECLINED), told)
        assertTrue(screen.get().isFinishing)
    }

    @Test
    fun aPcsOwnYesLeavesTheQuestionThere() {
        val screen = asked()
        val before = question
        afterAPcsTap {
            question.getButton(AlertDialog.BUTTON_POSITIVE).performClick()
            idle()
        }
        assertTrue(question !== before && question.isShowing)
        assertFalse(screen.get().isFinishing)
        assertTrue(told.isEmpty() && WifiSharing.waits("pc"))
    }

    @Test
    fun theQuestionGoesWithItsOffer() {
        val first = asked()
        // Taken back, or too old: the core's event takes it away.
        WifiSharing.takeOffer("pc", "a1")
        idle()
        assertTrue(first.get().isFinishing)
        first.pause().stop().destroy()
        assertFalse(question.isShowing)
        // Another one from the same PC takes its place.
        val second = asked()
        val third = asked(offer.copy(id = "a2"))
        idle()
        assertTrue(second.get().isFinishing)
        assertFalse(third.get().isFinishing)
        assertTrue("nobody said no", told.isEmpty())
    }

    @Test
    fun aQuestionMadeAnewAsksAgain() {
        val screen = asked()
        val before = question
        screen.recreate()
        idle()
        assertFalse(screen.get().isFinishing)
        assertTrue(question !== before && question.isShowing)
        assertTrue(told.isEmpty() && WifiSharing.waits("pc"))
    }

    @Test
    fun aQuestionLeftWithHomeWaitsAndIsAskedAgain() {
        val screen = asked()
        screen.pause().stop()
        idle()
        assertTrue(screen.get().isFinishing)
        screen.destroy()
        assertTrue("that's no answer", told.isEmpty() && WifiSharing.waits("pc"))
        WifiOffers.askAgain(app)
        assertEquals("a1", shadowOf(app).nextStartedActivity.getStringExtra(WifiOffers.EXTRA_OFFER))
        WifiSharing.takeOffer("pc", "a1")
        WifiOffers.askAgain(app)
        assertNull("it's over", shadowOf(app).nextStartedActivity)
    }

    @Test
    @Config(sdk = [29])
    fun android10HasNoWindow() {
        withWindow()
        assertNull(WifiSaving.intent(app, network(WifiSecurity.PSK)))
    }

    @Test
    fun aNameThatIsntTextIsKnown() {
        assertEquals("Café", WifiSaving.text("Café".toByteArray()))
        assertNull(WifiSaving.text(byteArrayOf(0x43, 0xFF.toByte())))
    }

    @Test
    fun whatTheWindowSaysReachesThePc() {
        fun result(code: Int) =
            Intent().putIntegerArrayListExtra(Settings.EXTRA_WIFI_NETWORK_RESULT_LIST, arrayListOf(code))
        assertEquals(WifiOutcome.DECLINED, WifiSaving.outcome(Activity.RESULT_CANCELED, null))
        assertEquals(WifiOutcome.SAVED, WifiSaving.outcome(Activity.RESULT_OK, result(Settings.ADD_WIFI_RESULT_SUCCESS)))
        assertEquals(WifiOutcome.SAVED, WifiSaving.outcome(Activity.RESULT_OK, null))
        assertEquals(WifiOutcome.EXISTS, WifiSaving.outcome(Activity.RESULT_OK, result(Settings.ADD_WIFI_RESULT_ALREADY_EXISTS)))
        assertEquals(
            WifiOutcome.FAILED,
            WifiSaving.outcome(Activity.RESULT_OK, result(Settings.ADD_WIFI_RESULT_ADD_OR_UPDATE_FAILED)),
        )
    }
}
