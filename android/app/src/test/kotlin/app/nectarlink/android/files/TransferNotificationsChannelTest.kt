// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.content.ContextWrapper
import android.net.Uri
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.links.LinkNotifications
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.media.WatchOffers
import app.nectarlink.core.ClipKind
import app.nectarlink.core.ClipSuggestion
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * Verifies notification helpers create their own channels before posting so
 * Android 8+ never silently drops notifications when ConnectionService has not
 * started (e.g. LocalSend without paired PCs, background service off, USB-only),
 * and handle a missing NotificationManager cleanly.
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class TransferNotificationsChannelTest {

    @Before
    fun setUp() {
        TransferNotifications.clearLastPostedForTest()
    }

    @After
    fun tearDown() {
        TransferNotifications.clearLastPostedForTest()
    }

    private fun appWithPermission(): Pair<Application, NotificationManager> {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val nm = app.getSystemService(NotificationManager::class.java)
        return app to nm
    }

    private fun contextWithoutNotificationManager(base: Context): Context = object : ContextWrapper(base) {
        override fun getApplicationContext(): Context = this
        override fun getSystemService(name: String): Any? =
            if (name == Context.NOTIFICATION_SERVICE) null else super.getSystemService(name)
    }

    private fun sampleTransfer(id: String, status: TransferStatus) = Transfer(
        id = id,
        deviceId = "pc",
        direction = TransferDirection.OUTGOING,
        names = listOf("report.pdf"),
        files = 1u,
        total = 2048uL,
        done = 1024uL,
        status = status,
        recording = false,
        markers = emptyList(),
        openOnArrival = false,
        shareOnArrival = false,
    )

    @Test
    fun `queueRefused creates transfer channels and posts on received channel`() {
        val (app, nm) = appWithPermission()
        assertNull(nm.getNotificationChannel("transfers"))
        assertNull(nm.getNotificationChannel("received"))

        TransferNotifications.queueRefused(app, "Queue full", "Too many files waiting")

        assertNotNull(nm.getNotificationChannel("transfers"))
        assertNotNull(nm.getNotificationChannel("received"))
        val posted = shadowOf(nm).allNotifications
        assertEquals(1, posted.size)
        assertEquals("received", posted[0].channelId)
    }

    @Test
    fun `update creates transfer channels for progress and failure notifications`() {
        val (app, nm) = appWithPermission()
        assertNull(nm.getNotificationChannel("transfers"))
        assertNull(nm.getNotificationChannel("received"))

        TransferNotifications.update(app, sampleTransfer("tx-chan-run", TransferStatus.Running), "Work PC")

        assertNotNull(nm.getNotificationChannel("transfers"))
        assertNotNull(nm.getNotificationChannel("received"))
        val running = shadowOf(nm).allNotifications
        assertEquals(1, running.size)
        assertEquals("transfers", running[0].channelId)

        TransferNotifications.update(
            app,
            sampleTransfer("tx-chan-fail", TransferStatus.Failed(reason = "unreachable")),
            "Work PC",
        )
        assertTrue(shadowOf(nm).allNotifications.any { it.channelId == "received" })
    }

    @Test
    fun `LinkNotifications and WatchOffers create the links channel before posting`() {
        val (app, nm) = appWithPermission()
        assertNull(nm.getNotificationChannel(LinkNotifications.CHANNEL))

        val postedClip = LinkNotifications.showClipSuggestion(
            app,
            "Work PC",
            ClipSuggestion(kind = ClipKind.WEB_LINK, actionLabel = "Open", target = "https://example.com"),
        )
        assertTrue(postedClip)
        assertNotNull(nm.getNotificationChannel(LinkNotifications.CHANNEL))
        assertTrue(shadowOf(nm).allNotifications.any { it.channelId == LinkNotifications.CHANNEL })

        // Verify showClipImageTooLarge recreates the channel and posts when absent.
        nm.cancelAll()
        nm.deleteNotificationChannel(LinkNotifications.CHANNEL)
        assertNull(nm.getNotificationChannel(LinkNotifications.CHANNEL))

        val postedLarge = LinkNotifications.showClipImageTooLarge(app, 25)
        assertTrue(postedLarge)
        assertNotNull(nm.getNotificationChannel(LinkNotifications.CHANNEL))
        assertTrue(shadowOf(nm).allNotifications.any { it.channelId == LinkNotifications.CHANNEL })

        // Verify WatchOffers also recreates the channel and posts when absent.
        nm.cancelAll()
        nm.deleteNotificationChannel(LinkNotifications.CHANNEL)
        assertNull(nm.getNotificationChannel(LinkNotifications.CHANNEL))

        val postedWatch = WatchOffers.show(app, "pc-1", "Work PC", "mpv", "Demo Video")
        assertTrue(postedWatch)
        assertNotNull(nm.getNotificationChannel(LinkNotifications.CHANNEL))
        assertTrue(shadowOf(nm).allNotifications.any { it.channelId == LinkNotifications.CHANNEL })
    }

    @Test
    fun `PcMedia post creates pc_media channel before posting`() {
        val (app, nm) = appWithPermission()
        assertNull(nm.getNotificationChannel(PcMedia.CHANNEL))
        val scope = CoroutineScope(Job())
        try {
            val media = PcMedia(context = app, scope = scope, send = { _, _, _, _ -> })
            val notification = Notification.Builder(app, PcMedia.CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle("Now playing")
                .build()
            assertTrue(media.post(notification))
            assertNotNull(nm.getNotificationChannel(PcMedia.CHANNEL))
            assertTrue(shadowOf(nm).allNotifications.any { it.channelId == PcMedia.CHANNEL })
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun `notification helpers degrade safely when NotificationManager is unavailable`() {
        val (app, _) = appWithPermission()
        val noNm = contextWithoutNotificationManager(app)

        TransferNotifications.createChannels(noNm)
        TransferNotifications.queueRefused(noNm, "Queue full", "Too many files waiting")
        TransferNotifications.update(noNm, sampleTransfer("tx-null-run", TransferStatus.Running), "Work PC")
        TransferNotifications.update(noNm, sampleTransfer("tx-null-fail", TransferStatus.Failed(reason = "denied")), "Work PC")

        LinkNotifications.createChannel(noNm)
        assertFalse(
            LinkNotifications.showClipSuggestion(
                noNm,
                "Work PC",
                ClipSuggestion(kind = ClipKind.WEB_LINK, actionLabel = "Open", target = "https://example.com"),
            ),
        )
        assertFalse(LinkNotifications.showClipImageTooLarge(noNm, 25))
        // LinkNotifications.show reads the link through the native core first,
        // which unit tests can't load, so it isn't called here.

        // WatchOffers.show may still open the Watch screen; it must not crash or post.
        WatchOffers.show(noNm, "pc-1", "Work PC", "mpv", "Demo Video")
        assertTrue(shadowOf(app.getSystemService(NotificationManager::class.java)).allNotifications.isEmpty())

        PcMedia.createChannel(noNm)
        val scope = CoroutineScope(Job())
        try {
            val media = PcMedia(context = noNm, scope = scope, send = { _, _, _, _ -> })
            val notification = Notification.Builder(app, PcMedia.CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle("Now playing")
                .build()
            assertFalse(media.post(notification))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun `received notification shows Open and Show in folder for ordinary files without duplicating for handoff`() {
        val (app, nm) = appWithPermission()
        val openLabel = app.getString(R.string.clip_action_open)
        val folderLabel = app.getString(R.string.timeline_action_folder)
        val installLabel = app.getString(R.string.transfer_install)
        val place = ReceivedFolder.defaultPlace(app)

        fun receivedTransfer(id: String, names: List<String>, files: UInt, openOnArrival: Boolean = false) = Transfer(
            id = id,
            deviceId = "pc",
            direction = TransferDirection.INCOMING,
            names = names,
            files = files,
            total = 2048uL,
            done = 2048uL,
            status = TransferStatus.Done(saved = emptyList()),
            recording = false,
            markers = emptyList(),
            openOnArrival = openOnArrival,
            shareOnArrival = false,
        )

        // Ordinary received file: both Open and Show in folder actions.
        TransferNotifications.received(
            context = app,
            transfer = receivedTransfer("tx-recv-img", listOf("photo.png"), 1u),
            files = listOf(ReceivedFiles.Published(Uri.parse("content://media/external/downloads/1"), "photo.png", "image/png", place)),
            pcName = "Work PC",
            into = null,
            isSafeDocument = { false },
        )
        val ordinaryActions = shadowOf(nm).allNotifications.single().actions?.map { it.title?.toString() }.orEmpty()
        assertEquals(listOf(openLabel, folderLabel), ordinaryActions)

        // Safe handoff document: Open appears once alongside Show in folder.
        nm.cancelAll()
        TransferNotifications.received(
            context = app,
            transfer = receivedTransfer("tx-recv-doc", listOf("report.pdf"), 1u, openOnArrival = true),
            files = listOf(ReceivedFiles.Published(Uri.parse("content://media/external/downloads/2"), "report.pdf", "application/pdf", place)),
            pcName = "Work PC",
            into = null,
            isSafeDocument = { true },
        )
        val handoffActions = shadowOf(nm).allNotifications.single().actions?.map { it.title?.toString() }.orEmpty()
        assertEquals(listOf(openLabel, folderLabel), handoffActions)

        // Folder transfer (not all files named): tap opens folder directly, no extra Open or Show in folder action.
        nm.cancelAll()
        TransferNotifications.received(
            context = app,
            transfer = receivedTransfer("tx-recv-dir", listOf("photo.png"), 2u),
            files = listOf(
                ReceivedFiles.Published(Uri.parse("content://media/external/downloads/3"), "photo.png", "image/png", place, folder = "Trip"),
                ReceivedFiles.Published(Uri.parse("content://media/external/downloads/4"), "note.txt", "text/plain", place, folder = "Trip"),
            ),
            pcName = "Work PC",
            into = null,
            isSafeDocument = { false },
        )
        val folderActions = shadowOf(nm).allNotifications.single().actions?.map { it.title?.toString() }.orEmpty()
        assertEquals(emptyList<String>(), folderActions)

        // Single APK: Install + Show in folder on non-Play builds (never Open), no actions on Play builds.
        nm.cancelAll()
        TransferNotifications.received(
            context = app,
            transfer = receivedTransfer("tx-recv-apk", listOf("app.apk"), 1u),
            files = listOf(
                ReceivedFiles.Published(
                    Uri.parse("content://media/external/downloads/5"),
                    "app.apk",
                    TransferNotifications.APK_MIME,
                    place,
                ),
            ),
            pcName = "Work PC",
            into = null,
            isSafeDocument = { false },
        )
        val apkActions = shadowOf(nm).allNotifications.single().actions?.map { it.title?.toString() }.orEmpty()
        val expectedApkActions = if (BuildConfig.PLAY) emptyList() else listOf(installLabel, folderLabel)
        assertEquals(expectedApkActions, apkActions)
    }
}
