// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wifi

import android.app.Activity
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
import android.provider.Settings
import app.nectarlink.android.R
import app.nectarlink.android.mirror.PcInput
import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiOffer
import app.nectarlink.core.WifiOutcome
import app.nectarlink.core.WifiSecurity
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

    @Test
    fun aPcsOwnTapLeavesTheQuestionAndOneThatsOverGoes() {
        // Kept in memory for the process, with a clock that starts over for each test.
        fun forgetTaps() = PcInput::class.java.getDeclaredField("lastTapMs").apply { isAccessible = true }.setLong(PcInput, 0)
        val manager = shadowOf(app.getSystemService(NotificationManager::class.java))
        shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        val offer = WifiOffer("a1", "Cafe", WifiSecurity.PSK, hidden = false)
        WifiSharing.offered("pc", offer)
        assertTrue(WifiOffers.show(app, "pc", "Desk", offer))
        val question = manager.allNotifications.single()
        assertEquals("a tap alone doesn't remove it", 0, question.flags and Notification.FLAG_AUTO_CANCEL)
        fun tap() = Robolectric.buildActivity(WifiSaveActivity::class.java, shadowOf(question.contentIntent).savedIntent).create()
        try {
            PcInput.pointerEntered("pc")
            PcInput.buttons(app, "pc", 1)
            PcInput.buttons(app, "pc", 0)
            tap()
            assertEquals(1, manager.allNotifications.size)
            assertNotNull("still there to answer", WifiSharing.takeOffer("pc", "a1"))
        } finally {
            PcInput.pointerLeft("pc")
            PcInput.stopPointer()
            forgetTaps()
        }
        tap()
        assertTrue(manager.allNotifications.isEmpty())
    }

    @Test
    fun withoutNotificationsTheOpenAppAsksFirst() {
        val offer = WifiOffer("a1", "Cafe", WifiSecurity.PSK, hidden = false)
        WifiSharing.offered("pc", offer)
        assertFalse("NectarLink isn't open", WifiOffers.ask(app, "pc", "Desk", offer))
        assertTrue(WifiSharing.waits("pc"))
        val screen = Robolectric.buildActivity(WifiSaveActivity::class.java, WifiOffers.askIntent(app, "pc", "Desk", offer)).create().get()
        assertFalse("it waits for the answer", screen.isFinishing)
        val question = ShadowAlertDialog.getLatestAlertDialog()
        assertTrue(question.isShowing)
        assertEquals(app.getString(R.string.wifi_offer_title, apart("Desk"), apart("Cafe")), shadowOf(question).title.toString())
        assertFalse("only one screen asks", WifiSharing.waits("pc"))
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
