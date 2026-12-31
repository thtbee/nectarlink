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
import app.nectarlink.android.mirror.PhoneScreenShare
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
import org.robolectric.shadows.ShadowSystemClock
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.time.Duration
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
        val second get() = asked.filter { it.first.startsWith(SECOND) }
        @Volatile var gate: CompletableDeferred<Unit>? = null
        @Volatile var onPause: () -> Unit = {}

        override fun now() = clock
        override suspend fun pause(ms: Long) {
            delay(5)
            onPause()
        }

        override fun connect(url: String, from: Long, etag: String?, direct: Boolean): HttpURLConnection {
            gate?.let { runBlocking { it.await() } }
            asked += Triple(url, from, etag)
            assertEquals("only the second place is asked directly", url.startsWith(SECOND), direct)
            val aFeed = url.endsWith(".sig.json")
            val answer = when {
                !url.startsWith(SECOND) -> if (aFeed) feedAnswer(url, etag) else apkAnswer(from)
                aFeed -> secondFeed()
                else -> secondApk(from)
            }
            return Connection(url, answer)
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
    /** The second place has nothing, unless a test says so. */
    private var secondFeed: () -> Answer = { Answer(404) }
    private var secondApk: (Long) -> Answer = { Answer(404) }

    /** All of the file from [from] on, as a server that goes on gives it. */
    private fun rest(bytes: ByteArray, from: Long): Answer = when (from) {
        0L -> Answer(200, bytes)
        else -> Answer(206, bytes.copyOfRange(from.toInt(), bytes.size), mapOf("Content-Range" to "bytes $from-999/1000"))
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
    fun anUpdateWaitsWhileAnotherDeviceSeesThisScreen() {
        val context = RuntimeEnvironment.getApplication()
        val seen = PhoneScreenShare.Question(1, "tablet", "Tab S9", canUse = true, maxSize = 1920, fps = 60, bitrate = 8_000_000)
        PhoneScreenShare.started(context, seen)
        try {
            assertTrue(AndroidUpdateSystem(context).inUse())
        } finally {
            PhoneScreenShare.over(context, seen.ask)
        }
    }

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
    fun `an install Android never answers doesn't hold up later updates`() = run {
        tapUpdate(found())
        handedOver()
        while (updater.installRuns) delay(1)
        // Android may still be at it.
        system.clock += 60_000
        updater.updateIfDue()
        assertTrue(updater.state.value is AppUpdater.State.Installing)

        system.clock += 5 * 60_000
        updater.updateIfDue()
        assertEquals(AppUpdater.Reason.Install, (updater.state.value as AppUpdater.State.Failed).reason)
        feed = "signed:" + feedText(version = "99.0.1")
        system.clock += 25L * 3600 * 1000
        updater.updateIfDue()
        assertEquals(2, system.installed.size)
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

    @Test
    fun `a download that failed goes on in an hour`() = run {
        val whole = apkAnswer
        apkAnswer = { throw IOException("offline") }
        updater.updateIfDue()
        assertEquals(AppUpdater.Reason.Offline, (updater.state.value as AppUpdater.State.Failed).reason)
        apkAnswer = whole
        updater.updateIfDue()
        assertTrue(system.installed.isEmpty())

        system.clock += 3600L * 1000
        updater.updateIfDue()
        assertEquals(1, system.installed.size)
    }

    @Test
    fun `the second place isn't asked while GitHub works`() = run {
        updater.updateIfDue()
        assertEquals(1, system.installed.size)
        assertTrue(system.second.isEmpty())
    }

    @Test
    fun `the second place isn't asked when GitHub serves an old feed`() = run {
        updater.setAutoInstall(false)
        feed = "signed:" + feedText(seq = 1_800_000_000)
        found()
        feed = "signed:" + feedText(version = "99.0.2", seq = 1_700_000_000)
        updater.checkNow()
        await<AppUpdater.State.UpToDate>()
        assertTrue(system.second.isEmpty())
    }

    @Test
    fun `the second place's feed is read when GitHub has no usable one`() = run {
        updater.setAutoInstall(false)
        secondFeed = { Answer(200, ("signed:" + feedText()).toByteArray(), mapOf("ETag" to "\"theirs\"")) }
        val github: List<() -> Answer> = listOf(
            { throw IOException("offline") },
            { throw java.net.SocketTimeoutException() },
            { Answer(301) },
            { Answer(404) },
            { Answer(429) },
            { Answer(503) },
            { Answer(200, "<html>moved</html>".toByteArray()) },
            { Answer(200, feedText(version = "99.9.9").toByteArray()) },
            { Answer(200, "signed:{}".toByteArray()) },
        )
        for (answer in github) {
            feedAnswer = { _, _ -> answer() }
            system.asked.clear()
            assertEquals("99.0.0", found().version)
            // GitHub first, each time anew and without the other's ETag.
            assertEquals(listOf("$GITHUB_FEEDS/stable.sig.json", "${SECOND}channels/stable.sig.json"), system.asked.map { it.first })
            assertTrue(system.asked.all { it.third == null })
        }
    }

    @Test
    fun `the second place's feed is held to the same rules`() = run {
        updater.setAutoInstall(false)
        feed = "signed:" + feedText(version = "0.0.1", seq = 1_800_000_000)
        updater.checkNow()
        await<AppUpdater.State.UpToDate>()
        feed = null
        val old = JSONObject(feedText(seq = 1_800_000_001)).put("signed_at", 1_000_000_000L).toString()
        for (bad in listOf("signed:" + feedText(seq = 1_700_000_000), feedText(seq = 1_800_000_001), "signed:$old", "<html></html>")) {
            secondFeed = { Answer(200, bad.toByteArray()) }
            val before = system.second.size
            updater.checkNow()
            // What GitHub's failure says, whatever the second place sent.
            val failed = updater.state.first { it is AppUpdater.State.Failed && system.second.size > before }
            assertEquals(AppUpdater.Reason.Offline, (failed as AppUpdater.State.Failed).reason)
        }
        // And what it does give counts from then on.
        secondFeed = { Answer(200, ("signed:" + feedText(seq = 1_800_000_100)).toByteArray()) }
        found()
        feed = "signed:" + feedText(version = "99.0.3", seq = 1_800_000_050)
        updater.checkNow()
        await<AppUpdater.State.UpToDate>()
        Unit
    }

    @Test
    fun `a check without internet waits for the second place once`() = run {
        prefs.edit().putString("channel", "nightly").commit()
        val nightly = AppUpdater(app, system)
        feedAnswer = { _, _ -> throw IOException("offline") }
        secondFeed = { throw IOException("offline") }
        nightly.checkNow()
        nightly.state.first { it is AppUpdater.State.Failed }
        assertEquals(3, system.asked.size)
        assertEquals(1, system.second.size)
    }

    @Test
    fun `an APK GitHub doesn't give comes from the second place, on from where it stopped`() = run {
        val update = found()
        apkAnswer = { from ->
            if (from == 0L) Answer(206, apk.copyOf(400), mapOf("Content-Range" to "bytes 0-999/1000")) else Answer(404)
        }
        secondApk = { from -> rest(apk, from) }
        tapUpdate(update)
        handedOver()
        assertEquals(listOf(Triple("${SECOND}v99.0.0/Nectarlink-99.0.0-android.apk", 400L, null)), system.second)
        assertTrue(system.installed.single().contentEquals(apk))
    }

    private fun githubApkAsked() = system.asked.count { it.first.endsWith(".apk") && !it.first.startsWith(SECOND) }

    @Test
    fun `the second place is asked soon when nothing comes from GitHub`() = run {
        val update = found()
        apkAnswer = { throw java.net.SocketTimeoutException() }
        secondApk = { from -> rest(apk, from) }
        // Where GitHub is blocked, the address Android checks the internet with often is too.
        system.net = UpdateNetwork.Unchecked
        var pauses = 0
        system.onPause = { pauses++ }
        tapUpdate(update)
        handedOver()
        assertEquals(2, githubApkAsked())
        assertEquals("only between the tries", 1, pauses)
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `one long try at GitHub is enough when nothing comes`() = run {
        val update = found()
        apkAnswer = {
            ShadowSystemClock.advanceBy(Duration.ofSeconds(60))
            throw java.net.SocketTimeoutException()
        }
        secondApk = { from -> rest(apk, from) }
        tapUpdate(update)
        handedOver()
        assertEquals(1, githubApkAsked())
    }

    @Test
    fun `GitHub is tried once when its feed didn't come either`() = run {
        feed = null
        secondFeed = { Answer(200, ("signed:" + feedText()).toByteArray()) }
        val update = found()
        apkAnswer = { throw java.net.SocketTimeoutException() }
        secondApk = { from -> rest(apk, from) }
        tapUpdate(update)
        handedOver()
        assertEquals(1, githubApkAsked())
    }

    @Test
    fun `a download that got somewhere, or an answer, keeps all the tries at GitHub`() = run {
        val update = found()
        secondApk = { from -> rest(apk, from) }
        apkAnswer = { from ->
            if (from == 0L) Answer(206, apk.copyOf(400), mapOf("Content-Range" to "bytes 0-999/1000")) else throw IOException("reset")
        }
        tapUpdate(update)
        handedOver()
        assertEquals(7, githubApkAsked())

        File(app.cacheDir, "updates").deleteRecursively()
        updater.installCancelled()
        system.asked.clear()
        apkAnswer = { Answer(503) }
        tapUpdate(update)
        while (system.installed.size < 2) delay(1)
        assertEquals(7, githubApkAsked())
    }

    @Test
    fun `GitHub gets all its tries when nothing comes from the second place either`() = run {
        val update = found()
        var tries = 0
        // The network is there, and only works some seconds later.
        system.net = UpdateNetwork.Unchecked
        apkAnswer = { from -> if (++tries <= 6) throw IOException("no route") else rest(apk, from) }
        secondApk = { throw IOException("no route") }
        var pauses = 0
        system.onPause = { if (++pauses == 10) system.net = UpdateNetwork.Unmetered }
        tapUpdate(update)
        handedOver()
        assertEquals(7, githubApkAsked())
        assertEquals(3, system.second.size)
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `an update neither place gives ends after all the tries`() = run {
        val update = found()
        apkAnswer = { throw IOException("no route") }
        secondApk = { throw IOException("no route") }
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Offline, await<AppUpdater.State.Failed>().reason)
        // Two, and then the seven it has when it's the only place.
        assertEquals(9, githubApkAsked())
        assertEquals(3, system.second.size)
    }

    @Test
    fun `a corrupt partial file retried patiently at GitHub starts over without re-asking the failing second place`() = run {
        val update = found()
        val updates = File(app.cacheDir, "updates").apply { mkdirs() }
        File(updates, "nectarlink-${sha(apk).take(16)}.apk.part").writeBytes(ByteArray(300))
        var tries = 0
        apkAnswer = { from -> if (++tries <= 2) throw IOException("no route") else rest(apk, from) }
        secondApk = { throw IOException("no route") }
        tapUpdate(update)
        handedOver()
        assertEquals(3, system.second.size)
        assertEquals(listOf(300L, 300L, 300L, 0L), system.asked.filter { it.first.endsWith(".apk") && !it.first.startsWith(SECOND) }.map { it.second })
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `corrupt bytes from the patient GitHub fallback report Damaged rather than Offline`() = run {
        val update = found()
        val updates = File(app.cacheDir, "updates").apply { mkdirs() }
        File(updates, "nectarlink-${sha(apk).take(16)}.apk.part").writeBytes(ByteArray(300))
        var tries = 0
        apkAnswer = { from -> if (++tries <= 2) throw IOException("no route") else rest(ByteArray(1000), from) }
        secondApk = { throw IOException("no route") }
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Damaged, await<AppUpdater.State.Failed>().reason)
        assertEquals(3, system.second.size)
        assertTrue(system.installed.isEmpty())
        assertTrue(updates.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `tries without a network don't count against GitHub`() = run {
        val update = found()
        var tries = 0
        apkAnswer = { from ->
            if (++tries <= 3) {
                system.net = UpdateNetwork.None
                throw IOException("offline")
            }
            rest(apk, from)
        }
        system.onPause = { system.net = UpdateNetwork.Unmetered }
        tapUpdate(update)
        handedOver()
        assertEquals(4, githubApkAsked())
        assertTrue(system.second.isEmpty())
    }

    @Test
    fun `an APK that's wrong at GitHub is loaded whole from the second place`() = run {
        val update = found()
        apkAnswer = { Answer(200, ByteArray(1000)) }
        secondApk = { from -> rest(apk, from) }
        tapUpdate(update)
        handedOver()
        assertEquals(listOf(0L), system.second.map { it.second })
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `a wrong start from GitHub is loaded again once`() = run {
        val update = found()
        apkAnswer = { from ->
            if (from == 0L) Answer(206, ByteArray(400), mapOf("Content-Range" to "bytes 0-999/1000")) else Answer(404)
        }
        secondApk = { from -> rest(apk, from) }
        tapUpdate(update)
        handedOver()
        assertEquals(listOf(400L, 0L), system.second.map { it.second })
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `bytes from the second place that don't match the feed never install`() = run {
        val update = found()
        apkAnswer = { Answer(503) }
        secondApk = { Answer(200, ByteArray(1000)) }
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Damaged, await<AppUpdater.State.Failed>().reason)
        assertTrue(system.installed.isEmpty())
        assertTrue(File(app.cacheDir, "updates").listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `an APK neither place gives is a failed download`() = run {
        val update = found()
        apkAnswer = { throw IOException("offline") }
        // A redirect isn't followed, nor asked for again.
        secondApk = { Answer(302) }
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Offline, await<AppUpdater.State.Failed>().reason)
        assertEquals(1, system.second.size)
        assertTrue(system.installed.isEmpty())
    }

    @Test
    fun `an automatic download doesn't go on at the second place over mobile data`() = run {
        apkAnswer = {
            system.net = UpdateNetwork.Metered
            Answer(404)
        }
        secondApk = { from -> rest(apk, from) }
        updater.updateIfDue()
        assertTrue(updater.state.value is AppUpdater.State.Available)
        assertTrue(system.second.isEmpty())
        assertTrue(system.installed.isEmpty())
    }

    @Test
    fun `only published versions and plain names have an address at the second place`() {
        assertEquals("${SECOND}v0.1.8-nightly.11/a_b.apk", AppUpdater.secondUrl("0.1.8-nightly.11", "a_b.apk"))
        for (version in listOf("", "0.1", "0.1.8-beta", "0.1.8+x", "0.1.8/..", "0.1.8\n")) {
            assertNull(version, AppUpdater.secondUrl(version, "a.apk"))
        }
        for (name in listOf("", "../a.apk", "a/b.apk", "a?b", "a%2fb")) assertNull(name, AppUpdater.secondUrl("0.1.8", name))
    }

    private companion object {
        const val SECOND = "https://downloads.nectarlink.org/"
        const val GITHUB_FEEDS = "https://raw.githubusercontent.com/thtbee/nectarlink/channels"
    }
}
