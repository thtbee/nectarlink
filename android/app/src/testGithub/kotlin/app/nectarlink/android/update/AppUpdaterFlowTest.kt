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
        val own get() = asked.filter { it.first.startsWith(OWN) }
        val github get() = asked.filter { !it.first.startsWith(OWN) }
        val githubApk get() = github.filter { it.first.endsWith(".apk") }
        val ownApk get() = own.filter { it.first.endsWith(".apk") }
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
            assertEquals("only our own address is asked directly", url.startsWith(OWN), direct)
            val aFeed = url.endsWith(".sig.json")
            val answer = when {
                !url.startsWith(OWN) -> if (aFeed) feedAnswer(url, etag) else apkAnswer(from)
                aFeed -> ownFeed()
                else -> ownApk(from)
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
    /** Our own address has nothing, unless a test says so. */
    private var ownFeed: () -> Answer = { Answer(404) }
    private var ownApk: (Long) -> Answer = { Answer(404) }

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
        assertEquals(listOf(0L, 400L), system.githubApk.map { it.second })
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
        assertEquals("both places", 2, tried)
        updater.updateIfDue()
        assertEquals(tried, system.asked.size)

        feed = "signed:" + feedText()
        system.clock += 3600L * 1000
        updater.updateIfDue()
        assertEquals(tried + 2, system.asked.size)
        system.clock += 2 * 3600L * 1000
        updater.updateIfDue()
        assertEquals(tried + 2, system.asked.size)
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

    private fun signed(text: String) = Answer(200, ("signed:$text").toByteArray(), mapOf("ETag" to "\"theirs\""))

    /** Our own address has the feed and the file. */
    private fun ownWorks() {
        ownFeed = { signed(feedText()) }
        ownApk = { from -> rest(apk, from) }
    }

    @Test
    fun `GitHub is asked once a day and for a tap while our own address works`() = run {
        updater.setAutoInstall(false)
        ownWorks()
        feed = null
        updater.updateIfDue()
        assertTrue(updater.state.value is AppUpdater.State.Available)
        assertEquals(1, system.github.size)
        // A check that isn't due by itself, as an install makes one.
        system.clock += 3600L * 1000
        tapUpdate((updater.state.value as AppUpdater.State.Available).update)
        handedOver()
        assertEquals("it didn't answer, and isn't waited for again", 1, system.github.size)
        assertTrue(system.installed.single().contentEquals(apk))
        assertEquals(1, system.ownApk.size)

        while (updater.installRuns) delay(1)
        updater.installCancelled()
        found()
        assertEquals("somebody waits for the newest", 2, system.github.size)
        while (updater.state.value !is AppUpdater.State.Available) delay(1)
        system.clock += 24L * 3600 * 1000
        updater.updateIfDue()
        assertEquals(3, system.github.size)
    }

    @Test
    fun `the feed signed last counts wherever it came from`() = run {
        updater.setAutoInstall(false)
        ownFeed = { signed(feedText(version = "99.0.1", seq = 1_800_000_000)) }
        feed = "signed:" + feedText(version = "99.0.2", seq = 1_800_000_060)
        assertEquals("99.0.2", found().version)
        // Ours is older than that now, and GitHub's servers have a still older copy.
        feed = "signed:" + feedText(version = "99.0.0", seq = 1_700_000_000)
        val before = system.github.size
        updater.checkNow()
        updater.state.first { it is AppUpdater.State.UpToDate && system.github.size > before }
        // One that was taken back: the newer feed names an older version.
        ownFeed = { signed(feedText(version = "99.0.1", seq = 1_800_000_120)) }
        assertEquals("99.0.1", found().version)
    }

    @Test
    fun `GitHub's feed is read when our own address has no usable one`() = run {
        updater.setAutoInstall(false)
        val old = JSONObject(feedText()).put("signed_at", 1_000_000_000L).toString()
        val own: List<() -> Answer> = listOf(
            { throw IOException("offline") },
            { throw java.net.SocketTimeoutException() },
            { Answer(301) },
            { Answer(404) },
            { Answer(429) },
            { Answer(503) },
            { Answer(200, "<html>moved</html>".toByteArray()) },
            { Answer(200, feedText(version = "99.9.9").toByteArray()) },
            { Answer(200, "signed:{}".toByteArray()) },
            { signed(old) },
        )
        for (answer in own) {
            ownFeed = answer
            system.asked.clear()
            system.clock += 25L * 3600 * 1000
            // Not a tap, which asks both. GitHub was asked just now, so that isn't why either.
            prefs.edit().putLong("githubAsked.stable", system.clock).commit()
            updater.updateIfDue()
            assertEquals("99.0.0", (updater.state.value as AppUpdater.State.Available).update.version)
            assertEquals(listOf("${OWN}channels/stable.sig.json", "$GITHUB_FEEDS/stable.sig.json"), system.asked.map { it.first })
        }
    }

    @Test
    fun `a feed that's worse than ours changes nothing`() = run {
        updater.setAutoInstall(false)
        ownFeed = { signed(feedText(seq = 1_800_000_000)) }
        val old = JSONObject(feedText(version = "99.0.5", seq = 1_800_000_001)).put("signed_at", 1_000_000_000L).toString()
        for (bad in listOf("signed:" + feedText(version = "99.0.4", seq = 1_700_000_000), feedText(version = "99.0.6"), "<html></html>")) {
            feed = bad
            val before = system.github.size
            updater.checkNow()
            val state = updater.state.first { it is AppUpdater.State.Available && system.github.size > before }
            assertEquals("99.0.0", (state as AppUpdater.State.Available).update.version)
        }
        // Without ours, one signed long ago offers nothing.
        ownFeed = { Answer(503) }
        feed = "signed:$old"
        updater.checkNow()
        await<AppUpdater.State.UpToDate>()
        Unit
    }

    @Test
    fun `a check without internet waits for our own address once`() = run {
        prefs.edit().putString("channel", "nightly").commit()
        val nightly = AppUpdater(app, system)
        feedAnswer = { _, _ -> throw IOException("offline") }
        ownFeed = { throw IOException("offline") }
        nightly.checkNow()
        nightly.state.first { it is AppUpdater.State.Failed }
        assertEquals(1, system.own.size)
        assertEquals(2, system.github.size)
    }

    @Test
    fun `an APK our own address doesn't give whole comes from GitHub, on from where it stopped`() = run {
        ownWorks()
        val update = found()
        ownApk = { from ->
            if (from == 0L) Answer(206, apk.copyOf(400), mapOf("Content-Range" to "bytes 0-999/1000")) else Answer(404)
        }
        tapUpdate(update)
        handedOver()
        assertEquals(
            listOf("v99.0.0/Nectarlink-99.0.0-android.apk" to 0L, "v99.0.0/Nectarlink-99.0.0-android.apk" to 400L),
            system.ownApk.map { it.first.removePrefix(OWN) to it.second },
        )
        assertEquals(listOf(400L), system.githubApk.map { it.second })
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `GitHub is asked at once when our own address gives nothing`() = run {
        val update = found()
        var pauses = 0
        system.onPause = { pauses++ }
        for ((times, answer) in listOf<() -> Answer>({ throw java.net.SocketTimeoutException() }, { Answer(503) }, { Answer(302) }).withIndex()) {
            ownApk = { answer() }
            system.asked.clear()
            File(app.cacheDir, "updates").deleteRecursively()
            tapUpdate(update)
            while (system.installed.size <= times) delay(1)
            assertEquals(1, system.ownApk.size)
            assertEquals(1, system.githubApk.size)
            while (updater.installRuns) delay(1)
            updater.installCancelled()
        }
        assertEquals(0, pauses)
    }

    @Test
    fun `a download that got somewhere keeps all its tries at our own address`() = run {
        ownWorks()
        val update = found()
        var tries = 0
        ownApk = { from ->
            when {
                from == 0L -> Answer(206, apk.copyOf(400), mapOf("Content-Range" to "bytes 0-999/1000"))
                ++tries < 6 -> throw IOException("reset")
                else -> rest(apk, from)
            }
        }
        tapUpdate(update)
        handedOver()
        assertEquals(7, system.ownApk.size)
        assertTrue(system.githubApk.isEmpty())
    }

    @Test
    fun `GitHub gets all its tries when nothing came from our own address`() = run {
        val update = found()
        var tries = 0
        apkAnswer = { from -> if (++tries <= 6) throw IOException("no route") else rest(apk, from) }
        ownApk = { throw IOException("no route") }
        tapUpdate(update)
        handedOver()
        assertEquals(7, system.githubApk.size)
        assertEquals(1, system.ownApk.size)
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `our own address is asked once more where GitHub is blocked`() = run {
        ownWorks()
        val update = found()
        apkAnswer = { throw java.net.SocketTimeoutException() }
        var tries = 0
        ownApk = { from -> if (++tries == 1) throw IOException("no route") else rest(apk, from) }
        tapUpdate(update)
        handedOver()
        assertEquals(2, system.ownApk.size)
        assertEquals(7, system.githubApk.size)
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `an update neither place gives ends after all the tries`() = run {
        val update = found()
        apkAnswer = { throw IOException("no route") }
        ownApk = { throw IOException("no route") }
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Offline, await<AppUpdater.State.Failed>().reason)
        assertEquals(7, system.githubApk.size)
        assertEquals(2, system.ownApk.size)

        // An answer that it isn't there isn't asked for again, nor is a redirect followed.
        ownApk = { Answer(302) }
        system.asked.clear()
        while (updater.installRuns) delay(1)
        tapUpdate(update)
        updater.state.first { it is AppUpdater.State.Failed && system.githubApk.size >= 7 }
        assertEquals(1, system.ownApk.size)
        assertTrue(system.installed.isEmpty())
    }

    @Test
    fun `tries without a network don't count against our own address`() = run {
        ownWorks()
        val update = found()
        var tries = 0
        ownApk = { from ->
            if (++tries <= 3) {
                system.net = UpdateNetwork.None
                throw IOException("offline")
            }
            rest(apk, from)
        }
        system.onPause = { system.net = UpdateNetwork.Unmetered }
        tapUpdate(update)
        handedOver()
        assertEquals(4, system.ownApk.size)
        assertTrue(system.githubApk.isEmpty())
    }

    @Test
    fun `a wrong APK is loaded whole from the other place`() = run {
        val update = found()
        ownApk = { Answer(200, ByteArray(1000)) }
        tapUpdate(update)
        handedOver()
        assertEquals(listOf(0L), system.githubApk.map { it.second })
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `a wrong start is loaded again once`() = run {
        val update = found()
        File(app.cacheDir, "updates").mkdirs()
        File(app.cacheDir, "updates/nectarlink-${sha(apk).take(16)}.apk.part").writeBytes(ByteArray(300))
        ownWorks()
        tapUpdate(update)
        handedOver()
        assertEquals(listOf(300L, 0L), system.ownApk.map { it.second })
        assertTrue(system.githubApk.isEmpty())
        assertTrue(system.installed.single().contentEquals(apk))
    }

    @Test
    fun `bytes that don't match the feed never install from either place`() = run {
        val update = found()
        apkAnswer = { Answer(503) }
        ownApk = { Answer(200, ByteArray(1000)) }
        tapUpdate(update)
        assertEquals(AppUpdater.Reason.Damaged, await<AppUpdater.State.Failed>().reason)
        assertTrue(system.installed.isEmpty())
        assertTrue(File(app.cacheDir, "updates").listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `an automatic download doesn't go on at GitHub over mobile data`() = run {
        ownFeed = { signed(feedText()) }
        ownApk = {
            system.net = UpdateNetwork.Metered
            Answer(404)
        }
        updater.updateIfDue()
        assertTrue(updater.state.value is AppUpdater.State.Available)
        assertTrue(system.githubApk.isEmpty())
        assertTrue(system.installed.isEmpty())
    }

    @Test
    fun `only published versions and plain names have an address of our own`() {
        assertEquals("${OWN}v0.1.8-nightly.11/a_b.apk", AppUpdater.ownUrl("0.1.8-nightly.11", "a_b.apk"))
        for (version in listOf("", "0.1", "0.1.8-beta", "0.1.8+x", "0.1.8/..", "0.1.8\n")) {
            assertNull(version, AppUpdater.ownUrl(version, "a.apk"))
        }
        for (name in listOf("", "../a.apk", "a/b.apk", "a?b", "a%2fb")) assertNull(name, AppUpdater.ownUrl("0.1.8", name))
    }

    private companion object {
        const val OWN = "https://downloads.nectarlink.org/"
        const val GITHUB_FEEDS = "https://raw.githubusercontent.com/offhive/nectarlink/channels"
    }
}
