// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.update

import android.app.Application
import android.app.NotificationManager
import android.content.Context
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import app.nectarlink.android.settings.CopiedSettings
import app.nectarlink.android.settings.SettingsImport
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.CopyOnWriteArrayList

/** Checking, downloading and installing, with a made-up GitHub and installer. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [30])
@ConscryptMode(ConscryptMode.Mode.OFF)
class AppUpdaterFlowTest {
    private class Answer(val code: Int, val body: ByteArray = ByteArray(0), val headers: Map<String, String> = emptyMap())

    private class Connection(url: String, private val answer: Answer) : HttpURLConnection(URL(url)) {
        override fun connect() = Unit
        override fun disconnect() = Unit
        override fun usingProxy() = false
        override fun getResponseCode(): Int = answer.code
        override fun getInputStream(): InputStream = ByteArrayInputStream(answer.body)
        override fun getHeaderField(name: String?): String? = answer.headers[name]
        override fun getContentLengthLong(): Long = answer.body.size.toLong()
    }

    private inner class System : UpdateSystem {
        override val main: CoroutineDispatcher = Dispatchers.Unconfined
        override val enabled = true
        override var abis = listOf("arm64-v8a", "armeabi-v7a")
        @Volatile var clock = 1_800_000_000_000L
        @Volatile var net = UpdateNetwork.Unmetered
        @Volatile var used = false
        val installed = CopyOnWriteArrayList<ByteArray>()
        val asked = CopyOnWriteArrayList<Triple<String, Long, String?>>()
        @Volatile var gate: CompletableDeferred<Unit>? = null
        @Volatile var onPause: () -> Unit = {}

        override fun now() = clock
        override suspend fun pause(ms: Long) {
            delay(5)
            onPause()
        }

        override fun connect(url: String, from: Long, etag: String?): HttpURLConnection {
            gate?.let { runBlocking { it.await() } }
            asked += Triple(url, from, etag)
            return Connection(url, if (url.endsWith(".sig.json")) feedAnswer(url, etag) else apkAnswer(from))
        }

        // Signed here is the text after "signed:".
        override fun openFeed(signed: ByteArray): String? =
            signed.decodeToString().takeIf { it.startsWith("signed:") }?.removePrefix("signed:")

        override fun network() = net
        override fun inUse() = used
        override fun canInstall() = true
        override fun commit(apk: File) {
            installed += apk.readBytes()
        }

        override suspend fun followUp() = Unit
    }

    private val app: Application = RuntimeEnvironment.getApplication()
    private val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
    private val system = System()
    private val apk = ByteArray(1000) { (it % 251).toByte() }
    private var feed: String? = "signed:" + feedText()
    private var feedAnswer: (String, String?) -> Answer = { url, _ ->
        val text = feed
        when {
            !url.endsWith("stable.sig.json") -> Answer(404)
            text == null -> throw IOException("offline")
            else -> Answer(200, text.toByteArray())
        }
    }
    private var apkAnswer: (Long) -> Answer = { from ->
        if (from == 0L) {
            Answer(200, apk)
        } else {
            Answer(206, apk.copyOfRange(from.toInt(), apk.size), mapOf("Content-Range" to "bytes $from-999/1000"))
        }
    }
    // The first choice is kept, so the version these tests are built as doesn't matter.
    private val updater by lazy {
        prefs.edit().putString("channel", "stable").commit()
        AppUpdater(app, system)
    }

    private fun sha(bytes: ByteArray) =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    private fun feedText(version: String = "99.0.0", bytes: ByteArray = apk, seq: Long? = null): String {
        val name = "Nectarlink-$version-android.apk"
        val feed = JSONObject(
            """{"schema":1,"channel":"stable","version":"$version","notes":"https://github.com/thtbee/nectarlink/releases",
                "files":[{"name":"$name","url":"https://github.com/thtbee/nectarlink/releases/download/v$version/$name",
                "sha256":"${sha(bytes)}","size":1000}]}""",
        )
        if (seq != null) feed.put("seq", seq)
        return feed.toString()
    }

    private fun run(block: suspend CoroutineScope.() -> Unit) = runBlocking { withTimeout(20_000, block) }

    private suspend inline fun <reified S : AppUpdater.State> await(): S = updater.state.first { it is S } as S

    /** The app says it's installing just before it hands the file to Android. */
    private suspend fun handedOver(times: Int = 1) {
        await<AppUpdater.State.Installing>()
        while (system.installed.size < times) delay(1)
    }

    /** On the phone everything runs on the main thread, so no tap falls into the end of an install. */
    private suspend fun tapUpdate(update: AppUpdater.Update) {
        while (updater.installRuns) delay(1)
        updater.requestInstall(update)
    }

    private suspend fun found(): AppUpdater.Update {
        updater.checkNow()
        return await<AppUpdater.State.Available>().update
    }

    private fun notifications() = shadowOf(app.getSystemService(NotificationManager::class.java)).allNotifications

    private fun mayNotify() = shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)

    @Test
    fun `an update is found, downloaded, checked and installed`() = run {
        updater.updateIfDue()
        assertTrue(system.installed.single().contentEquals(apk))
        assertTrue(updater.state.value is AppUpdater.State.Installing)
    }

    /** An import saves the update choices where this reads them ([CopiedSettings]). */
    @Test
    fun `the update choices of an import are taken`() = run {
        assertTrue(updater.autoCheck.value && updater.autoInstall.value)
        val imported = mapOf("updates.check" to false, "updates.install" to false, "updates.channel" to "nightly")
            .mapKeys { checkNotNull(CopiedSettings.byKey(it.key)) }
        assertTrue(SettingsImport.begin(app, imported))
        updater.settingsImported()
        assertFalse(updater.autoCheck.value || updater.autoInstall.value)
        assertEquals(AppUpdater.Channel.Nightly, updater.channel.value)
    }

    @Test
    fun `a caller that goes away doesn't stop the updater or leave it stuck`() = run {
        val gate = CompletableDeferred<Unit>()
        system.gate = gate
        updater.setAutoInstall(false)
        val screen = launch(Dispatchers.Default) { updater.updateIfDue() }
        await<AppUpdater.State.Checking>()
        screen.cancelAndJoin()
        gate.complete(Unit)
        await<AppUpdater.State.Available>()

        val before = system.asked.size
        updater.checkNow()
        updater.state.first { it is AppUpdater.State.Available && system.asked.size > before }
        Unit
    }

    @Test
    fun `a download goes on where it stopped`() = run {
        var first = true
        val whole = apkAnswer
        apkAnswer = { from ->
            if (first) {
                first = false
                // 400 of 1000 bytes, then the connection ends.
                Answer(206, apk.copyOf(400), mapOf("Content-Range" to "bytes 0-999/1000"))
            } else {
                whole(from)
            }
        }
        tapUpdate(found())
        handedOver()
        assertEquals(listOf(0L, 400L), system.asked.filter { it.first.endsWith(".apk") }.map { it.second })
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `a server that doesn't continue starts the file over`() = run {
        File(app.cacheDir, "updates").mkdirs()
        File(app.cacheDir, "updates/nectarlink-${sha(apk).take(16)}.apk.part").writeBytes(ByteArray(300))
        apkAnswer = { Answer(200, apk) }
        tapUpdate(found())
        handedOver()
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `bytes that don't match the feed never install`() = run {
        val update = found()
        apkAnswer = { Answer(200, ByteArray(1000)) }
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Damaged, await<AppUpdater.State.Failed>().reason)
        assertTrue(system.installed.isEmpty())
        // Nor is what came kept for next time.
        assertTrue(File(app.cacheDir, "updates").listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `a feed that isn't signed is refused, also just before installing`() = run {
        val update = found()
        feed = feedText()
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Unverified, await<AppUpdater.State.Failed>().reason)
        updater.checkNow()
        assertNull((updater.state.first { it is AppUpdater.State.Failed && it.update == null } as AppUpdater.State.Failed).update)
        assertTrue(system.installed.isEmpty())
    }

    @Test
    fun `an unchanged feed is read from the kept copy`() = run {
        feedAnswer = { url, etag ->
            when {
                !url.endsWith("stable.sig.json") -> Answer(404)
                etag == "\"one\"" -> Answer(304)
                else -> Answer(200, feed!!.toByteArray(), mapOf("ETag" to "\"one\""))
            }
        }
        found()
        val before = system.asked.size
        updater.checkNow()
        updater.state.first { it is AppUpdater.State.Available && system.asked.size > before }
        assertEquals("\"one\"", system.asked.last().third)
    }

    @Test
    fun `a build taken back doesn't install, one that can't be looked up does`() = run {
        val update = found()
        feed = "signed:" + feedText(version = "0.0.1")
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Withdrawn, await<AppUpdater.State.Failed>().reason)
        assertTrue(system.installed.isEmpty())

        feed = null
        tapUpdate(update)
        handedOver()
        assertEquals(1, system.installed.size)
    }

    @Test
    fun `an old copy of the feed doesn't take an update back`() = run {
        feed = "signed:" + feedText(seq = 1_800_000_000)
        val update = found()
        feed = "signed:" + feedText(version = "0.0.1", seq = 1_700_000_000)
        tapUpdate(update)
        handedOver()
        Unit
    }

    @Test
    fun `mobile data gets a notification, not a download`() = run {
        mayNotify()
        system.net = UpdateNetwork.Metered
        updater.updateIfDue()
        assertTrue(updater.state.value is AppUpdater.State.Available)
        assertTrue(system.asked.none { it.first.endsWith(".apk") })
        assertEquals(1, notifications().size)

        // On Wi-Fi it installs, and the notification goes.
        system.net = UpdateNetwork.Unmetered
        updater.updateIfDue()
        assertEquals(1, system.installed.size)
        assertTrue(notifications().isEmpty())
    }

    @Test
    fun `a tap on Update downloads on any network`() = run {
        system.net = UpdateNetwork.Metered
        tapUpdate(found())
        handedOver()
        assertEquals(1, system.installed.size)
    }

    @Test
    fun `an automatic update waits until the app isn't in use`() = run {
        system.used = true
        var paused = 0
        system.onPause = {
            // In use for three looks, then not.
            if (++paused == 3) system.used = false
        }
        updater.updateIfDue()
        handedOver()
        assertEquals(1, system.installed.size)
        assertTrue("two quiet looks in a row", paused >= 4)
    }

    @Test
    fun `an update Android asks about is prepared once`() = run {
        updater.updateIfDue()
        assertEquals(1, system.installed.size)
        // Android's answer: the user has to say yes.
        updater.notifyReady(android.content.Intent("confirm"))
        assertTrue(updater.state.value is AppUpdater.State.Available)

        repeat(3) {
            system.clock += 25L * 3600 * 1000
            updater.updateIfDue()
        }
        assertEquals(1, system.installed.size)

        // A newer one is news again, and a tap always works.
        feed = "signed:" + feedText(version = "99.0.1")
        system.clock += 25L * 3600 * 1000
        updater.updateIfDue()
        assertEquals(2, system.installed.size)
        updater.installDeclined()
        tapUpdate((updater.state.value as AppUpdater.State.Available).update)
        handedOver(3)
        assertEquals(3, system.installed.size)
    }

    @Test
    fun `an automatic update Android refuses is left to the user, who hears of it`() = run {
        mayNotify()
        updater.updateIfDue()
        assertEquals(1, system.installed.size)
        updater.installFailed()
        assertTrue(updater.state.value is AppUpdater.State.Failed)
        assertEquals(1, notifications().size)

        repeat(3) {
            system.clock += 25L * 3600 * 1000
            updater.updateIfDue()
        }
        assertEquals(1, system.installed.size)
        assertEquals(1, notifications().size)

        // A tap still installs it, and a newer one installs by itself again.
        tapUpdate((updater.state.value as AppUpdater.State.Available).update)
        handedOver(2)
        updater.installFailed()
        while (updater.installRuns) delay(1)
        feed = "signed:" + feedText(version = "99.0.1")
        system.clock += 25L * 3600 * 1000
        updater.updateIfDue()
        assertEquals(3, system.installed.size)
    }

    @Test
    fun `a check that failed is due again in an hour, one that worked in a day`() = run {
        updater.setAutoInstall(false)
        feed = null
        updater.updateIfDue()
        val tried = system.asked.size
        updater.updateIfDue()
        assertEquals(tried, system.asked.size)

        feed = "signed:" + feedText()
        system.clock += 3600L * 1000
        updater.updateIfDue()
        assertEquals(tried + 1, system.asked.size)
        system.clock += 2 * 3600L * 1000
        updater.updateIfDue()
        assertEquals(tried + 1, system.asked.size)
        assertFalse(updater.state.value is AppUpdater.State.Failed)
    }
}
