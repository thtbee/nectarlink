// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.update

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.core.net.toUri
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.diag.FollowUpSchedule
import app.nectarlink.android.ui.MainActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.security.MessageDigest

/**
 * Updates from the project's releases: checks the channel's signed feed (a small JSON
 * file per channel, see the PC app's `feed.rs`), and installs a newer signed APK
 * after checking it against the SHA-256 the feed lists. A feed only counts once
 * its signatures hold against the keys built into the app. It also says when it
 * was signed (`seq`, `signed_at`): a feed older than one already taken for its
 * channel is refused, and one signed too long ago reads as "no update known".
 * Android only installs it over this app when it's signed with the same
 * key, so only release builds update themselves (debug builds are signed
 * differently).
 *
 * A paired PC checks on a schedule and tells the phone when a build is out
 * ([onHint]), so the phone rarely needs to check on its own.
 *
 * Downloads resume where they stopped: across a dropped or changed network
 * (it waits for one to come back), and across restarts of the app.
 *
 * Feeds and APKs come from the project's own address ([OWN_PLACE]), and from GitHub
 * when that doesn't give one. Both are asked for a feed when somebody waits for the
 * answer or a PC heard of a new version, and once a day: the feed signed last counts.
 * The signatures and the hash in the signed feed decide, never the address, so neither
 * can bring anything the other couldn't.
 */
@androidx.compose.runtime.Stable
class AppUpdater internal constructor(context: Context, private val system: UpdateSystem) {
    constructor(context: Context) : this(context, AndroidUpdateSystem(context.applicationContext))

    private val context = context.applicationContext
    internal val prefs = context.getSharedPreferences("updates", Context.MODE_PRIVATE)

    /** Checks and installs outlive the screen or service that started them. */
    private val scope = CoroutineScope(SupervisorJob() + system.main)
    private val busy = Mutex()

    /** Whether an install still runs: its last state shows a moment before it's over. */
    internal val installRuns: Boolean get() = busy.isLocked

    /** A newer build, with its APK's hash from the signed feed. */
    @androidx.compose.runtime.Immutable
    data class Update(
        val version: String,
        val notesUrl: String,
        internal val apkUrl: String,
        internal val apkName: String,
        internal val sha256: String,
        /** A nightly's name ("Amber Clover"). */
        val name: String? = null,
    ) {
        /** How to name it to people: "0.1.5" or "Nightly 7 (Amber Clover)". */
        fun title(context: Context): String {
            val n = nightlyBuild(version) ?: return version
            return if (name != null) context.getString(R.string.update_nightly_named, n, name) else context.getString(R.string.update_nightly, n)
        }
    }

    /** Which builds this install updates to. */
    enum class Channel(val key: String) {
        Stable("stable"),
        Nightly("nightly"),
        ;

        companion object {
            fun parse(key: String?): Channel? = entries.firstOrNull { it.key == key }
        }
    }

    /** When a feed was signed, in Unix seconds; feeds from before stamps have neither. */
    internal data class Stamp(val seq: Long?, val signedAt: Long?)

    /** What a feed's stamp says about it (the same rules as `nectarlink-feed-signature`). */
    internal sealed interface Freshness {
        /** News: read it, and keep its `seq` as the channel's highest. */
        data object Fresh : Freshness

        /** Older than a feed already taken for the channel: refused. */
        data class Replayed(val seq: Long, val highest: Long) : Freshness

        /** Signed longer ago than the channel's limit: no update known. Its `seq` still counts. */
        data class Stale(val days: Long) : Freshness
    }

    sealed interface State {
        data object Idle : State
        data object Checking : State

        /** A check found nothing newer. */
        data object UpToDate : State
        data class Available(val update: Update) : State

        /** Waiting for the user to let NectarLink install apps; continues when they have. */
        data class NeedsPermission(val update: Update) : State

        /** `total` is 0 until the size is known. */
        data class Downloading(val update: Update, val done: Long, val total: Long, val waitingForNetwork: Boolean) : State

        /** Waiting for Android (and the user) to install it. */
        data class Installing(val update: Update) : State
        data class Failed(val update: Update?, val reason: Reason) : State
    }

    /**
     * Unverified: a feed came but its signatures don't hold against the built-in keys.
     * Withdrawn: the build isn't in the feed any more.
     */
    enum class Reason { Offline, Damaged, Install, Unverified, Withdrawn }

    private val _state = MutableStateFlow<State>(State.Idle)
    val state: StateFlow<State> = _state.asStateFlow()

    /** Whether this build updates itself. */
    val enabled: Boolean get() = system.enabled

    private val _autoInstall = MutableStateFlow(prefs.getBoolean(AUTO_INSTALL, true))

    /** Whether a newer release installs by itself, without asking (Settings). */
    val autoInstall: StateFlow<Boolean> = _autoInstall.asStateFlow()

    fun setAutoInstall(on: Boolean) {
        prefs.edit { putBoolean(AUTO_INSTALL, on) }
        _autoInstall.value = on
        if (on && _autoCheck.value) cancelAvailableNotification()
    }

    private val _autoCheck = MutableStateFlow(prefs.getBoolean(AUTO_CHECK, true))

    /**
     * Whether this phone checks for updates by itself: on its schedule, and when a
     * paired PC hears of one (Settings). The "Check for updates" button checks either way.
     */
    val autoCheck: StateFlow<Boolean> = _autoCheck.asStateFlow()

    fun setAutoCheck(on: Boolean) {
        prefs.edit { putBoolean(AUTO_CHECK, on) }
        _autoCheck.value = on
        if (on && _autoInstall.value) cancelAvailableNotification()
    }

    // Kept from the first run: going by the version alone, a nightly install would leave
    // Nightly as soon as it took a release.
    private val _channel = MutableStateFlow(
        Channel.parse(prefs.getString(UPDATE_CHANNEL, null))
            ?: channelOf(BuildConfig.VERSION_NAME).also { own -> prefs.edit { putString(UPDATE_CHANNEL, own.key) } },
    )

    /** The channel picked in Settings, or the one the first build run here came from. */
    val channel: StateFlow<Channel> = _channel.asStateFlow()

    /** Follows `channel` from now on, and checks it now. */
    fun setChannel(channel: Channel) {
        if (_channel.value == channel) return
        prefs.edit { putString(UPDATE_CHANNEL, channel.key) }
        _channel.value = channel
        scope.launch { check(both = true) }
    }

    /** Another phone's settings were imported: takes the update choices saved with them. */
    fun settingsImported() {
        setAutoInstall(prefs.getBoolean(AUTO_INSTALL, true))
        setAutoCheck(prefs.getBoolean(AUTO_CHECK, true))
        Channel.parse(prefs.getString(UPDATE_CHANNEL, null))?.let(::setChannel)
    }

    /** Told when a feed shows a build, so the phone can pass it on to its PCs. */
    @Volatile var onFeedSeen: ((channel: String, version: String) -> Unit)? = null

    private var lastHintCheck = 0L

    /**
     * A paired device heard of `version` on `channel`: if it's for this install's
     * channel and newer, check now (and install, with automatic updates on), at
     * most every [HINT_EVERY_MS]. Only a hint: the feed decides what installs.
     */
    fun onHint(channel: String, version: String) {
        val heard = Channel.parse(channel) ?: return
        if (!enabled || !_autoCheck.value || !(heard == Channel.Stable || _channel.value == Channel.Nightly)) return
        if (!isNewer(version, BuildConfig.VERSION_NAME)) return
        val now = SystemClock.elapsedRealtime()
        if (lastHintCheck != 0L && now - lastHintCheck < HINT_EVERY_MS) return
        lastHintCheck = now
        Log.i(TAG, "heard of $version on $channel")
        scope.launch { updateNow() }
    }

    /**
     * For the background: checks when due and, with automatic updates on, installs a newer
     * release. Android 12 and later install it without asking once NectarLink has installed
     * itself before; otherwise a notification asks for one tap. With automatic checks off
     * only the follow-up runs ([FollowUpSchedule]).
     *
     * The work is this updater's own: a caller that's cancelled only stops waiting for it.
     */
    suspend fun updateIfDue() {
        if (!enabled) return
        followUpIfDue()
        endUnansweredInstall()
        scope.launch {
            if (!_autoCheck.value || isBusy()) return@launch
            checkIfDue()
            installIfAutomatic()
        }.join()
    }

    /** Checks now and, with automatic updates on, installs what it finds. */
    private suspend fun updateNow() {
        if (!enabled || isBusy()) return
        check(both = true)
        installIfAutomatic()
    }

    /**
     * Installs what a check found, when automatic updates are on and it can happen without
     * getting in the way: downloaded over a network that isn't metered, once per build where
     * Android asks the user, and not while NectarLink is in use (the install ends the app).
     */
    private suspend fun installIfAutomatic() {
        val available = (_state.value as? State.Available)?.update ?: return
        // Found for another channel than the one picked now: not this one's to install.
        if (availableFor != _channel.value) return
        if (!_autoInstall.value || !system.canInstall()) return
        // Android asked about this build already and the user hasn't said yes, or didn't install it: it's theirs to start.
        if (prefs.getString(LEFT_TO_USER, null) == available.version) return
        val downloaded = isDownloaded(available)
        if (!downloaded && system.network() != UpdateNetwork.Unmetered) return notifyAvailable(available)
        if (downloaded && system.inUse()) return installWhenUnused()
        install(available, automatic = true)
    }

    /** When the last APK went to Android's installer. */
    private var handedOverAt = 0L

    /**
     * Android doesn't answer when its prompt is left open or swiped away. After a while that
     * counts as not installed, or no update would be looked for until the app is closed.
     */
    private fun endUnansweredInstall() {
        if (_state.value !is State.Installing || installRuns) return
        if (system.now() - handedOverAt !in 0 until ANSWER_WITHIN_MS) installFailed()
    }

    private var waitingForQuiet: Job? = null

    /** Installs the downloaded update once NectarLink has been out of use for a little while. */
    private fun installWhenUnused() {
        if (waitingForQuiet?.isActive == true) return
        waitingForQuiet = scope.launch {
            var quiet = 0
            // The hourly look starts this again after that.
            repeat(QUIET_LOOKS) {
                system.pause(QUIET_EVERY_MS)
                if (_state.value !is State.Available) return@launch
                quiet = if (system.inUse()) 0 else quiet + 1
                if (quiet >= 2) {
                    waitingForQuiet = null
                    return@launch installIfAutomatic()
                }
            }
        }
    }

    /** The channel the update in [State.Available] was found for. */
    @Volatile private var availableFor: Channel? = null

    /**
     * Checks when due: daily on Stable, hourly on Nightly (call when the
     * app comes to the front), and an hour after a check or a download that failed. A paired PC's
     * hints ([onHint]) come sooner. Never with automatic checks off.
     */
    private suspend fun checkIfDue() {
        val lastCheck = prefs.getLong(LAST_CHECK, 0)
        val due = checkDue(_autoCheck.value, _channel.value, lastCheck, system.now(), prefs.getLong(LAST_TRY, 0))
        // One downloaded before the app was closed only waits to be installed.
        val waiting = _state.value is State.Idle && _autoInstall.value && updatesDir().listFiles().orEmpty().any { it.extension == "apk" }
        if (due || waiting) check()
    }

    /**
     * Checks now, at [both] places when it has to know of the newest build there is; returns whether
     * an update is available. Leaves an install in progress alone.
     */
    private suspend fun check(both: Boolean = false): Boolean {
        if (!enabled || isBusy()) return _state.value is State.Available
        try {
            while (true) {
                val channel = _channel.value
                _state.value = State.Checking
                val found = withContext(Dispatchers.IO) {
                    runCatching { latest(channel, both) }.onFailure { Log.i(TAG, "couldn't check for updates", it) }
                }
                // The channel changed while this ran (its own check found this one
                // busy): what was found is for the old one, so check the new one.
                if (_channel.value != channel) continue
                prefs.edit {
                    putLong(LAST_TRY, system.now())
                    if (found.isSuccess) putLong(LAST_CHECK, system.now())
                }
                availableFor = channel
                _state.value = found.fold(
                    onSuccess = { latest -> latest.update?.let { State.Available(it) } ?: State.UpToDate },
                    onFailure = { State.Failed(null, if (it is UnverifiedFeed) Reason.Unverified else Reason.Offline) },
                )
                found.onSuccess { latest ->
                    if (latest.update != null) {
                        if (!installsByItself()) notifyAvailable(latest.update)
                    } else {
                        cancelAvailableNotification(clearRemembered = true)
                    }
                }
                return _state.value is State.Available
            }
        } finally {
            // However it ended, the next check can run.
            _state.update { if (it is State.Checking) State.Idle else it }
        }
    }

    /** Whether a newer build is installed without the user having to look for it. */
    private fun installsByItself(): Boolean = _autoCheck.value && _autoInstall.value && system.canInstall()

    /** Sends a report that couldn't go before, and reads what became of the others, when it's due. */
    private fun followUpIfDue() {
        val now = system.now()
        if (!FollowUpSchedule.due(prefs.getLong(LAST_FOLLOW_UP, 0), now)) return
        followUp(now)
    }

    private fun followUp(now: Long) {
        prefs.edit { putLong(LAST_FOLLOW_UP, now) }
        scope.launch(Dispatchers.IO) { runCatching { system.followUp() } }
    }

    /** Checks now, from a button. */
    fun checkNow() {
        scope.launch {
            check(both = true)
            if (enabled) followUp(system.now())
        }
    }

    private fun isBusy(): Boolean = _state.value.let {
        it is State.Downloading || it is State.Installing || it is State.Checking
    }

    /**
     * The newest build for this install's channel, if newer, from the feeds:
     * Stable reads the stable one, Nightly both, since a release newer than the
     * last nightly is for nightly installs too.
     */
    private fun latest(channel: Channel, both: Boolean = false): Latest {
        val feeds = if (channel == Channel.Nightly) listOf(Channel.Stable, Channel.Nightly) else listOf(Channel.Stable)
        var newest: Update? = null
        var failure: Exception? = null
        var outdated = false
        val again = Again(both)
        for (feedChannel in feeds) {
            val feed = try {
                fetchFeed(feedChannel, again) ?: continue
            } catch (_: OutdatedFeed) {
                outdated = true
                continue
            } catch (e: IOException) {
                if (failure !is UnverifiedFeed) failure = e
                continue
            } catch (e: org.json.JSONException) {
                if (failure !is UnverifiedFeed) failure = e
                continue
            }
            runCatching { onFeedSeen?.invoke(feedChannel.key, feed.getString("version")) }
            val update = feedUpdate(feed, BuildConfig.VERSION_NAME, system.abis) ?: continue
            if (newest == null || isNewer(update.version, newest.version)) newest = update
        }
        // Only signed feeds count: falling back to GitHub's releases would let
        // whoever can change them get around the signature. A feed that failed
        // is said, unless the other one found an update anyway: "up to date"
        // would hide a feed that's broken or tampered with.
        if (newest == null) failure?.let { throw it }
        return Latest(newest, outdated)
    }

    /**
     * What the feeds offer. [outdated]: one of them was older than what this phone has
     * seen (a server's old copy), so a build that isn't in it may still be there.
     */
    internal data class Latest(val update: Update?, val outdated: Boolean)

    /** What one check that reads more than one feed knows about the places. [both]: GitHub is asked whatever ours says. */
    private class Again(val both: Boolean) {
        /** Ours couldn't be reached a moment ago: the next feed doesn't wait for it too. */
        var ownOutOfReach = false
    }

    /**
     * The channel's feed from the project's own address and GitHub, which is asked when ours gives
     * no usable one, for a check of both, and once a day, so a copy at ours that isn't renewed any
     * more never keeps an update from anyone. Null when the newest was signed too long ago, or none
     * is published. When neither gives one, GitHub's failure is what's said.
     */
    private fun fetchFeed(channel: Channel, again: Again): JSONObject? {
        var ownFailure: Exception? = null
        val own = if (again.ownOutOfReach) {
            null
        } else {
            try {
                ownFeed(channel, again)
            } catch (e: IOException) {
                ownFailure = e
                null
            } catch (e: org.json.JSONException) {
                ownFailure = e
                null
            }
        }
        if (own != null && !again.both && !githubIsDue(channel)) return own
        val failure: Exception = try {
            // Judged after ours: it's only news when it was signed at the same time or later.
            return githubFeed(channel) ?: own
        } catch (e: IOException) {
            e
        } catch (e: org.json.JSONException) {
            e
        }
        if (own != null) {
            Log.i(TAG, "GitHub has no newer ${channel.key} feed: $failure")
            return own
        }
        // Neither has one: none is published.
        if (listOf(failure, ownFailure).all { it is HttpStatus && it.code == HttpURLConnection.HTTP_NOT_FOUND }) return null
        Log.i(TAG, "nectarlink.org has no ${channel.key} feed either: $ownFailure")
        throw failure
    }

    /** Whether GitHub wasn't asked for the channel's feed for a day. */
    private fun githubIsDue(channel: Channel): Boolean =
        system.now() - prefs.getLong("$GITHUB_ASKED${channel.key}", 0) !in 0 until CHECK_EVERY_MS

    /**
     * The feed at the project's own address, held to all that GitHub's is. It isn't kept, and its
     * ETag isn't either: those are GitHub's.
     */
    private fun ownFeed(channel: Channel, again: Again): JSONObject? {
        val connection = try {
            system.connect("${OWN_PLACE}channels/${channel.key}.sig.json", direct = true).also { it.responseCode }
        } catch (e: IOException) {
            again.ownOutOfReach = true
            throw e
        }
        val envelope = try {
            if (connection.responseCode != HttpURLConnection.HTTP_OK) throw HttpStatus(connection.responseCode)
            readLimited(connection, MAX_FEED)
        } finally {
            connection.disconnect()
        }
        val text = system.openFeed(envelope) ?: throw UnverifiedFeed()
        return takeFeed(channel, checkedFeed(JSONObject(text), channel))
    }

    /**
     * GitHub's feed, checked for what it must be, or null when it was signed too
     * long ago. Read signed (`<channel>.sig.json`) and only kept once its
     * signatures hold against the keys built into the app. A conditional
     * request: while the feed is unchanged GitHub answers 304, and the signed
     * copy kept from last time is opened again, so a key this build no longer
     * trusts can't live on in it.
     */
    private fun githubFeed(channel: Channel): JSONObject? {
        val etagKey = "signedFeedEtag.${channel.key}"
        val envelopeKey = "signedFeedEnvelope.${channel.key}"
        // Earlier builds kept the opened feed, not what was signed.
        val legacyKey = "signedFeedBody.${channel.key}"
        if (prefs.contains(legacyKey)) prefs.edit { remove(legacyKey) }
        val etag = prefs.getString(etagKey, null)
        // Also when it doesn't answer: where it's blocked, one check a day waits for it.
        prefs.edit { putLong("$GITHUB_ASKED${channel.key}", system.now()) }
        val connection = system.connect("$FEEDS${channel.key}.sig.json", etag = etag?.takeIf { prefs.contains(envelopeKey) })
        val feed = try {
            when (val code = connection.responseCode) {
                HttpURLConnection.HTTP_NOT_MODIFIED -> {
                    val kept = prefs.getString(envelopeKey, null) ?: throw IOException("no kept feed")
                    val text = system.openFeed(kept.toByteArray(Charsets.UTF_8)) ?: run {
                        prefs.edit { remove(etagKey).remove(envelopeKey) }
                        throw UnverifiedFeed()
                    }
                    checkedFeed(JSONObject(text), channel)
                }
                HttpURLConnection.HTTP_OK -> {
                    val envelope = readLimited(connection, MAX_FEED)
                    val text = system.openFeed(envelope) ?: throw UnverifiedFeed()
                    val newEtag = connection.getHeaderField("ETag")?.takeIf { it.length <= 200 }
                    val checked = checkedFeed(JSONObject(text), channel)
                    prefs.edit {
                        if (newEtag != null) {
                            putString(etagKey, newEtag).putString(envelopeKey, String(envelope, Charsets.UTF_8))
                        } else {
                            remove(etagKey).remove(envelopeKey)
                        }
                    }
                    checked
                }
                else -> throw HttpStatus(code)
            }
        } finally {
            connection.disconnect()
        }
        return takeFeed(channel, feed)
    }

    /**
     * The feed if it's news. Throws [OutdatedFeed] (with a log line) when it's older
     * than one already taken for the channel (served again), and is null when it was
     * signed too long ago. Neither fails the check. A feed without a stamp is only
     * taken before any stamped feed has been seen.
     */
    private fun takeFeed(channel: Channel, feed: JSONObject): JSONObject? {
        val seqKey = "$FEED_SEQ${channel.key}"
        val highest = if (prefs.contains(seqKey)) prefs.getLong(seqKey, 0) else null
        val stamp = stampOf(feed)
        val verdict = freshness(stamp, highest, system.now() / 1000, maxAgeSeconds(channel))
        if (verdict is Freshness.Replayed) {
            Log.w(TAG, "refused the ${channel.key} feed: seq ${verdict.seq} is older than ${verdict.highest}")
            throw OutdatedFeed()
        }
        val after = highestAfter(stamp, highest)
        if (after != null && after != highest) prefs.edit { putLong(seqKey, after) }
        if (verdict is Freshness.Stale) {
            Log.i(TAG, "the ${channel.key} feed was signed ${verdict.days} days ago; no update known")
            return null
        }
        return feed
    }

    /** Whether this app may install apps (the user allows it once, in Settings). */
    fun canInstall(): Boolean = system.canInstall()

    /** Android's screen where the user lets NectarLink install updates. */
    fun allowInstallsIntent(): Intent =
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, "package:${context.packageName}".toUri())
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    /**
     * The user tapped Update. Starts the install, or, when Android first needs
     * the user to allow installs, returns the screen for that; the update then
     * continues by itself once they come back ([onAppResumed]).
     */
    fun requestInstall(update: Update): Intent? {
        if (!canInstall()) {
            _state.value = State.NeedsPermission(update)
            return allowInstallsIntent()
        }
        scope.launch { install(update) }
        return null
    }

    /** The app is in front again: carries on an update the user was allowing. */
    fun onAppResumed() {
        val waiting = (_state.value as? State.NeedsPermission)?.update
        if (waiting != null) {
            if (canInstall()) scope.launch { install(waiting) }
            return
        }
    }

    /**
     * The "update available" notification was tapped. After a cold start the card is empty, so
     * look again then. Only on that tap: an ordinary start never checks with automatic checks off.
     */
    fun onUpdateNotificationOpened() {
        if (_state.value is State.Idle && prefs.getString(NOTIFIED_VERSION, null)?.let { isNewer(it, BuildConfig.VERSION_NAME) } == true) {
            scope.launch { check() }
        }
    }

    /**
     * Re-checks the signed feed, downloads, checks and hands the newest update to Android's
     * installer. An [automatic] one downloads only over a network that isn't metered, and
     * waits until NectarLink isn't in use.
     */
    private suspend fun install(update: Update, automatic: Boolean = false) {
        if (!busy.tryLock()) return
        try {
            prefs.edit { putBoolean(LAST_AUTOMATIC, automatic) }
            if (!canInstall()) {
                _state.value = State.NeedsPermission(update)
                return
            }
            val channel = _channel.value
            _state.value = State.Downloading(update, 0, 0, waitingForNetwork = false)
            val target = when (
                val choice = withContext(Dispatchers.IO) {
                    resolveInstallUpdate(
                        remembered = update,
                        onError = { Log.i(TAG, "couldn't re-check for updates before installing ${update.version}", it) },
                    ) { latest(channel) }
                }
            ) {
                is InstallChoice.Refuse -> {
                    cancelAvailableNotification(clearRemembered = true)
                    // Nobody asked for an automatic one, so one that's gone isn't news.
                    val quiet = automatic && choice.reason == Reason.Withdrawn
                    _state.value = if (quiet) State.UpToDate else State.Failed(update, choice.reason)
                    return
                }
                is InstallChoice.Install -> {
                    if (choice.refreshed) {
                        prefs.edit { putLong(LAST_CHECK, system.now()) }
                        availableFor = channel
                        _state.value = State.Available(choice.update)
                    }
                    choice.update
                }
            }
            cancelAvailableNotification()
            _state.value = State.Downloading(target, 0, 0, waitingForNetwork = false)
            val apk = withContext(Dispatchers.IO) { runCatching { download(target, automatic) } }.getOrElse {
                if (it is NoFreeNetwork) {
                    // Wi-Fi went away in the middle: what's here is kept for the next time.
                    _state.value = State.Available(target)
                    notifyAvailable(target)
                    return
                }
                Log.w(TAG, "update download failed", it)
                // Goes on where it stopped at the next check: in an hour, as after one that failed.
                if (it !is DamagedException) prefs.edit { remove(LAST_CHECK).putLong(LAST_TRY, system.now()) }
                _state.value = State.Failed(target, if (it is DamagedException) Reason.Damaged else Reason.Offline)
                return
            }
            if (automatic && system.inUse()) {
                _state.value = State.Available(target)
                installWhenUnused()
                return
            }
            _state.value = State.Installing(target)
            withContext(Dispatchers.IO) { runCatching { system.commit(apk) } }.onFailure {
                Log.w(TAG, "couldn't start the install", it)
                installFailed()
            }
            handedOverAt = system.now()
        } finally {
            // However it ended, the next one can run.
            _state.update { if (it is State.Downloading) State.Available(it.update) else it }
            busy.unlock()
        }
    }

    private fun updatesDir() = File(context.cacheDir, UPDATES_DIR)

    private fun apkName(update: Update) = "nectarlink-${update.sha256.take(16)}.apk"

    /** Whether [update]'s APK is here already. Its hash is checked again before it installs. */
    private fun isDownloaded(update: Update): Boolean = File(updatesDir(), apkName(update)).isFile

    private class DamagedException : Exception("checksum mismatch")

    /** A feed whose signatures don't hold against the keys built into the app. */
    internal class UnverifiedFeed : IOException("the feed's signature doesn't hold")

    /** A feed older than one already taken for its channel. */
    private class OutdatedFeed : IOException("the feed is older than one already seen")

    /** Nothing at all came from a place, so it was left before it had all its tries. */
    private class SilentPlace(cause: IOException) : IOException(cause)

    /** An automatic download's network went away, and no other that isn't metered came. */
    private class NoFreeNetwork : Exception("no network that isn't metered")

    /**
     * The verified APK. Kept under a name taken from its expected hash, so a
     * partial download only ever continues into the same file.
     */
    private suspend fun download(update: Update, automatic: Boolean): File {
        val expected = update.sha256
        val dir = updatesDir().apply { mkdirs() }
        val name = apkName(update)
        val apk = File(dir, name)
        val part = File(dir, "$name.part")
        dir.listFiles()?.filter { it != apk && it != part }?.forEach { it.deleteRecursively() }
        if (apk.isFile && sha256(apk) == expected) return apk
        apk.delete()

        val own = ownUrl(update.version, update.apkName)
        val had = part.length()
        var ownFailure: Exception? = null
        if (own != null) {
            ownFailure = load(part, expected) {
                retrying(update, automatic, silentTries = 1, direct = true) { fetchInto(update, own, part, direct = true) }
            } ?: return keep(part, apk)
            Log.i(TAG, "nectarlink.org didn't give ${update.apkName} ($ownFailure); asking GitHub")
        }
        val before = part.length()
        // What gave something works. Where GitHub is blocked, nothing ever comes from there.
        val silentTries = SILENT_TRIES.takeIf { before > had }
        val failure = load(part, expected) {
            retrying(update, automatic, silentTries, waits = own == null) { fetchInto(update, update.apkUrl, part) }
        } ?: return keep(part, apk)
        if (failure is DamagedException || ownFailure is DamagedException) throw DamagedException()
        // GitHub gave nothing either. The phone may just have found a network, and GitHub is blocked
        // in some. An error from ours is an answer, and stays the same a moment later.
        val answered = ownFailure is HttpStatus || ownFailure?.cause is HttpStatus
        if (own == null || answered || part.length() != before) throw failure
        val again = load(part, expected) {
            retrying(update, automatic, silentTries = 1, direct = true, waits = false) { fetchInto(update, own, part, direct = true) }
        } ?: return keep(part, apk)
        throw if (again is DamagedException) again else failure
    }

    /** Has [fetch] fill [part], going on with what's there. Null once it has the hash [expected], or why not. */
    private suspend fun load(part: File, expected: String, fetch: suspend () -> Unit): Exception? {
        while (true) {
            // What's there already may be what's wrong, so then it's loaded whole, once.
            val goesOn = part.length() > 0
            try {
                fetch()
            } catch (e: DamagedException) {
                part.delete()
                return e
            } catch (e: IOException) {
                return e
            }
            if (sha256(part) == expected) return null
            part.delete()
            if (!goesOn) return DamagedException()
        }
    }

    private fun keep(part: File, apk: File): File {
        if (!part.renameTo(apk)) throw IOException("can't keep the download")
        return apk
    }

    /**
     * Runs [block], and after a network error waits for a connection and
     * tries again. Gives up after [MAX_ATTEMPTS] tries in a row that got
     * nowhere; any progress resets the count. An [automatic] download goes on only over
     * a network that isn't metered. [silentTries]: how often it's tried on a network while
     * nothing has come at all, for a file that's at another place too. [direct]: from the
     * project's own address. Without [waits], no network is waited for before something came:
     * that was done for the place before.
     */
    private suspend fun retrying(
        update: Update,
        automatic: Boolean,
        silentTries: Int?,
        direct: Boolean = false,
        waits: Boolean = true,
        block: suspend () -> Unit,
    ) {
        var failures = 0
        var lastDone = downloaded()
        var arrived = false
        // How long the tries took, without the waits between them.
        var tried = 0L
        while (true) {
            if (automatic && system.network() == UpdateNetwork.Metered) throw NoFreeNetwork()
            val since = SystemClock.elapsedRealtime()
            try {
                return block()
            } catch (e: DamagedException) {
                throw e
            } catch (e: IOException) {
                if (e is HttpStatus && e.code in 300..499 && e.code != 408 && e.code != 429) throw e
                tried += SystemClock.elapsedRealtime() - since
                if (downloaded() > lastDone) arrived = true
                failures = nextFailure(failures, lastDone).also { lastDone = downloaded() }
                val network = system.network()
                val offline = network == UpdateNetwork.None || network == UpdateNetwork.Unchecked && automatic
                if (failures > MAX_ATTEMPTS || !waits && !arrived && offline) throw e
                // An error is an answer: the place is there, and may only be busy.
                val silent = !arrived && !offline && (silentTries == 1 || e !is HttpStatus)
                if (silentTries != null && silent && (failures >= silentTries || tried >= SILENT_FOR_MS)) throw SilentPlace(e)
            }
            setWaiting(update, true)
            // While there's another place to ask, Android's check of the network isn't waited for.
            awaitNetwork(automatic, checked = !direct && (arrived || silentTries == null))
            system.pause(BACKOFF_MS[(failures - 1).coerceIn(0, BACKOFF_MS.lastIndex)])
            setWaiting(update, false)
        }
    }

    private fun downloaded(): Long = (_state.value as? State.Downloading)?.done ?: 0

    private fun nextFailure(failures: Int, lastDone: Long): Int = if (downloaded() > lastDone) 1 else failures + 1

    private fun setWaiting(update: Update, waiting: Boolean) {
        _state.update { s ->
            if (s is State.Downloading && s.update == update) s.copy(waitingForNetwork = waiting) else s
        }
    }

    /**
     * Waits (up to two minutes) for a network that reaches the internet, for an
     * [automatic] download one that isn't metered. Without [checked], one Android
     * couldn't reach the internet through will do when the user asked for the update.
     */
    private suspend fun awaitNetwork(automatic: Boolean, checked: Boolean) {
        repeat((NETWORK_WAIT_MS / NETWORK_LOOK_MS).toInt()) {
            val network = system.network()
            if (network == UpdateNetwork.Unmetered || network == UpdateNetwork.Metered && !automatic) return
            if (network == UpdateNetwork.Unchecked && !automatic && !checked) return
            system.pause(NETWORK_LOOK_MS)
        }
    }

    /** Downloads into `part`, continuing from what it already holds. */
    private fun fetchInto(update: Update, url: String, part: File, direct: Boolean = false) {
        val have = part.length()
        val connection = system.connect(url, from = have, direct = direct)
        try {
            val append = when (val code = connection.responseCode) {
                HttpURLConnection.HTTP_PARTIAL -> true
                HttpURLConnection.HTTP_OK -> false
                // Asked for bytes past the end: it's all here already.
                416 -> return
                else -> throw HttpStatus(code)
            }
            val total = if (append) {
                rangeTotal(connection.getHeaderField("Content-Range")) ?: (have + connection.contentLengthLong)
            } else {
                connection.contentLengthLong
            }
            if (total > MAX_APK) throw DamagedException()
            var done = if (append) have else 0L
            var lastReport = 0L
            report(update, done, total)
            FileOutputStream(part, append).use { output ->
                connection.inputStream.use { input ->
                    val buffer = ByteArray(256 * 1024)
                    while (true) {
                        val read = input.read(buffer)
                        if (read < 0) break
                        done += read
                        if (done > MAX_APK) throw DamagedException()
                        output.write(buffer, 0, read)
                        val now = SystemClock.elapsedRealtime()
                        if (now - lastReport > PROGRESS_EVERY_MS) {
                            lastReport = now
                            report(update, done, total)
                        }
                    }
                }
            }
            report(update, done, total)
            if (total > 0 && done < total) throw IOException("download ended early")
        } finally {
            connection.disconnect()
        }
    }

    private fun report(update: Update, done: Long, total: Long) {
        _state.value = State.Downloading(update, done, maxOf(total, 0), waitingForNetwork = false)
    }

    /** Android's answer: ask the user to confirm, or it's done (or failed). */
    class InstallResult : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val updater = (context.applicationContext as NectarlinkApplication).updater
            // An older session, given up for a newer one: not about the install in progress.
            if (!InstallSessions.isCurrent(intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1))) return
            when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                    val confirm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                    } else {
                        @Suppress("DEPRECATION")
                        intent.getParcelableExtra(Intent.EXTRA_INTENT)
                    }?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    if (confirm == null) {
                        updater.installFailed()
                        return
                    }
                    // Started by the user: Android's prompt opens now. In the background it
                    // can't, so a notification waits for the tap.
                    if (updater.prefs.getBoolean(LAST_AUTOMATIC, false)) {
                        updater.notifyReady(confirm)
                    } else {
                        runCatching { context.startActivity(confirm) }.onFailure { updater.notifyReady(confirm) }
                    }
                }
                // This process is replaced; the new version says it's updated (onUpdated).
                PackageInstaller.STATUS_SUCCESS -> Unit
                // The user said no to Android's prompt: the update is still there to install.
                PackageInstaller.STATUS_FAILURE_ABORTED -> updater.installDeclined()
                else -> {
                    Log.w(TAG, "install failed: ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                    updater.installFailed()
                }
            }
        }
    }

    private fun channel(manager: NotificationManager) {
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_updates), NotificationManager.IMPORTANCE_DEFAULT),
        )
    }

    private fun availableChannel(manager: NotificationManager) {
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL_AVAILABLE,
                context.getString(R.string.channel_update_available),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                setSound(null, null)
                enableVibration(false)
            },
        )
    }

    private fun mayNotify(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    /**
     * Quiet "NectarLink <version> is available" notification for an update that doesn't
     * install by itself now (automatic updates off or not allowed, or only mobile data):
     * once per version, replaced in place when a newer version arrives.
     */
    private fun notifyAvailable(update: Update) {
        val lastNotified = prefs.getString(NOTIFIED_VERSION, null)
        if (!shouldNotifyAvailable(BuildConfig.STORE, enabled, autoInstall = false, update.version, lastNotified)) return
        if (!mayNotify()) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        availableChannel(manager)
        val open = Intent(context, MainActivity::class.java)
            .putExtra(MainActivity.EXTRA_OPEN_UPDATE, true)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val tap = PendingIntent.getActivity(
            context,
            AVAILABLE_ID,
            open,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL_AVAILABLE)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.update_title, update.title(context)))
            .setContentText(context.getString(R.string.update_available_text))
            .setContentIntent(tap)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .build()
        manager.notify(AVAILABLE_ID, notification)
        prefs.edit { putString(NOTIFIED_VERSION, update.version) }
    }

    private fun cancelAvailableNotification(clearRemembered: Boolean = false) {
        context.getSystemService(NotificationManager::class.java)?.cancel(AVAILABLE_ID)
        if (clearRemembered) prefs.edit { remove(NOTIFIED_VERSION) }
    }

    /** "NectarLink 0.2.0 is ready", opening Android's install prompt when tapped. */
    internal fun notifyReady(confirm: Intent) {
        val update = (_state.value as? State.Installing)?.update
        val version = update?.title(context).orEmpty()
        update?.let { leaveToUser(it) }
        // Return to Available so UpdateCard shows an actionable Update button instead of
        // remaining wedged in Installing when the confirmation dialog could not open immediately.
        installCancelled()
        if (!mayNotify()) return
        val manager = context.getSystemService(NotificationManager::class.java)
        channel(manager)
        val tap = PendingIntent.getActivity(context, READY_ID, confirm, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.update_ready_title, version))
            .setContentText(context.getString(R.string.update_ready_text))
            .setContentIntent(tap)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .build()
        manager.notify(READY_ID, notification)
    }

    /**
     * The new version's first run after an update (StartupReceiver): clears
     * the download and says so. Android doesn't let an app open its own window
     * from the background, so the notification opens it.
     */
    fun onUpdated() {
        runCatching { File(context.cacheDir, UPDATES_DIR).deleteRecursively() }
        val manager = context.getSystemService(NotificationManager::class.java)
        manager?.cancel(READY_ID)
        manager?.cancel(AVAILABLE_ID)
        prefs.edit { remove(NOTIFIED_VERSION).remove(LEFT_TO_USER) }
        if (!mayNotify() || manager == null) return
        channel(manager)
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return
        val tap = PendingIntent.getActivity(
            context,
            UPDATED_ID,
            launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.update_done_title, BuildConfig.VERSION_NAME))
            .setContentText(context.getString(R.string.update_done_text))
            .setContentIntent(tap)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .build()
        manager.notify(UPDATED_ID, notification)
    }

    /**
     * Android didn't install it. An automatic one would fail the same way at every check, with the
     * whole APK copied each time: it's the user's to start now, and a notification says it's there.
     */
    internal fun installFailed() {
        val update = (_state.value as? State.Installing)?.update
        _state.value = State.Failed(update, Reason.Install)
        if (update == null || !prefs.getBoolean(LAST_AUTOMATIC, false)) return
        leaveToUser(update)
        // Also when it was said before: installing took that notification away.
        cancelAvailableNotification(clearRemembered = true)
        notifyAvailable(update)
    }

    internal fun installCancelled() {
        _state.update { s -> (s as? State.Installing)?.update?.let { State.Available(it) } ?: s }
    }

    /** The user said no to Android's prompt: the update stays, and isn't prepared again by itself. */
    internal fun installDeclined() {
        (_state.value as? State.Installing)?.update?.let { leaveToUser(it) }
        installCancelled()
    }

    private fun leaveToUser(update: Update) = prefs.edit { putString(LEFT_TO_USER, update.version) }

    /** What to do with an update after looking at the feeds once more. */
    internal sealed interface InstallChoice {
        /** [refreshed]: the feeds answered with this one. */
        data class Install(val update: Update, val refreshed: Boolean) : InstallChoice
        data class Refuse(val reason: Reason) : InstallChoice
    }

    companion object {
        private const val TAG = "AppUpdater"
        /** The channels' signed feeds: `<FEEDS><channel>.sig.json`. */
        private const val FEEDS = "https://raw.githubusercontent.com/offhive/nectarlink/channels/"

        /**
         * Asked first for a feed or an APK: `channels/<channel>.sig.json` and
         * `v<version>/<file name>`, filled by the release workflows. No feed names it.
         */
        private const val OWN_PLACE = "https://downloads.nectarlink.org/"

        /**
         * The project on GitHub, as it's called now and as it was before it moved: a feed may
         * name files and pages of nothing else. GitHub sends the old address on, which is the one
         * the feeds name, as versions up to 0.1.9-nightly.1 take no other.
         */
        private val PROJECTS = listOf("https://github.com/offhive/nectarlink/", "https://github.com/thtbee/nectarlink/")
        private const val FEED_SCHEMA = 1
        /** The highest `seq` taken per channel: `feedSeq.<channel>`. */
        private const val FEED_SEQ = "feedSeq."
        /** When GitHub was last asked per channel: `githubAsked.<channel>`. */
        private const val GITHUB_ASKED = "githubAsked."
        private const val DAY_SECONDS = 24L * 3600
        /** How long a stable feed stays news: releases can be months apart. */
        internal const val STABLE_MAX_AGE = 180 * DAY_SECONDS
        /** How long a nightly feed stays news. */
        internal const val NIGHTLY_MAX_AGE = 60 * DAY_SECONDS
        private const val MAX_FEED = 64 * 1024
        private const val UPDATE_CHANNEL = "channel"
        /** When the feeds were last read, and when that was last tried. */
        private const val LAST_CHECK = "lastCheck"
        private const val LAST_TRY = "lastTry"
        private const val LAST_FOLLOW_UP = "lastFollowUp"

        /** The version Android asked the user about, that they said no to, or that Android didn't install by itself. */
        private const val LEFT_TO_USER = "leftToUser"
        private const val AUTO_INSTALL = "autoInstall"
        private const val AUTO_CHECK = "autoCheck"
        private const val LAST_AUTOMATIC = "lastAutomatic"
        private const val NOTIFIED_VERSION = "notifiedVersion"
        private const val UPDATES_DIR = "updates"
        private const val CHANNEL = "updates"
        private const val CHANNEL_AVAILABLE = "update_available"
        private const val READY_ID = 0x0D47
        private const val UPDATED_ID = 0x0D48
        private const val AVAILABLE_ID = 0x0D49
        private const val CHECK_EVERY_MS = 24L * 3600 * 1000
        private const val NIGHTLY_CHECK_EVERY_MS = 1L * 3600 * 1000

        /** Hints from paired devices start a check at most this often. */
        private const val HINT_EVERY_MS = 10L * 60 * 1000
        private const val MAX_APK = 300L * 1024 * 1024
        private const val MAX_ATTEMPTS = 6

        /** Tries at GitHub while nothing comes at all, when ours works, and how long they may take before there's no other one. */
        private const val SILENT_TRIES = 2
        private const val SILENT_FOR_MS = 25_000L
        private const val NETWORK_WAIT_MS = 2L * 60 * 1000
        private const val NETWORK_LOOK_MS = 1_000L

        /** Looks whether NectarLink is out of use, a minute apart for the hour until the next check. */
        private const val QUIET_EVERY_MS = 60_000L
        private const val QUIET_LOOKS = 60

        /** A check that failed is tried again after this long. */
        private const val RETRY_CHECK_MS = 1L * 3600 * 1000

        /** How long Android may take to install, or to say that it didn't. */
        private const val ANSWER_WITHIN_MS = 5L * 60 * 1000
        private const val PROGRESS_EVERY_MS = 150L
        private val BACKOFF_MS = longArrayOf(1_000, 2_000, 4_000, 8_000, 15_000, 30_000)

        /** A response other than the one expected. */
        internal class HttpStatus(val code: Int) : IOException("HTTP $code")

        private fun readLimited(connection: HttpURLConnection, limit: Int): ByteArray = connection.inputStream.use { input ->
            val out = java.io.ByteArrayOutputStream()
            val buffer = ByteArray(16 * 1024)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                if (out.size() + read > limit) throw IOException("too large")
                out.write(buffer, 0, read)
            }
            out.toByteArray()
        }

        /** The channel a build belongs to: nightlies to Nightly, everything else to Stable. */
        fun channelOf(version: String): Channel = if (nightlyBuild(version) != null) Channel.Nightly else Channel.Stable

        /**
         * Whether a scheduled check is due at `now`: automatic checks are on and the last
         * check was longer ago than the channel checks (daily on Stable, hourly on Nightly).
         * After one that failed at [lastTry], the next is due an hour later. Times in the
         * future (a clock set back) count as long ago.
         */
        internal fun checkDue(autoCheck: Boolean, channel: Channel, lastCheck: Long, now: Long, lastTry: Long = 0): Boolean {
            if (!autoCheck) return false
            val every = if (channel == Channel.Nightly) NIGHTLY_CHECK_EVERY_MS else CHECK_EVERY_MS
            return now - lastCheck !in 0 until every && now - lastTry !in 0 until RETRY_CHECK_MS
        }

        /**
         * Whether to post the quiet "update available" notification for [version]:
         * only in self-updating GitHub builds, only when it doesn't install by itself,
         * and once per version (never repeated for [lastNotifiedVersion], replaced
         * when a newer version arrives).
         */
        internal fun shouldNotifyAvailable(
            store: String,
            enabled: Boolean,
            autoInstall: Boolean,
            version: String,
            lastNotifiedVersion: String?,
        ): Boolean = store == "github" &&
            enabled &&
            !autoInstall &&
            version.isNotEmpty() &&
            version != lastNotifiedVersion

        /**
         * What to do with [remembered] after re-checking the signed feeds before downloading:
         * install the build they offer now, or, when they couldn't be read (offline) or only an
         * old copy came, [remembered] itself. Refused when the feeds no longer offer any
         * (it was taken back) or their signature doesn't hold.
         */
        internal fun resolveInstallUpdate(
            remembered: Update,
            onError: (Exception) -> Unit = {},
            fetchLatest: () -> Latest,
        ): InstallChoice = try {
            val latest = fetchLatest()
            when {
                latest.update != null -> InstallChoice.Install(latest.update, refreshed = true)
                latest.outdated -> InstallChoice.Install(remembered, refreshed = false)
                else -> InstallChoice.Refuse(Reason.Withdrawn)
            }
        } catch (e: UnverifiedFeed) {
            onError(e)
            InstallChoice.Refuse(Reason.Unverified)
        } catch (e: Exception) {
            onError(e)
            InstallChoice.Install(remembered, refreshed = false)
        }

        /**
         * Where the project's own address has the file [name] of [version]: only for a published version
         * (`1.2.3` or `1.2.3-nightly.4`) and a plain file name, null for anything else.
         */
        internal fun ownUrl(version: String, name: String): String? =
            "${OWN_PLACE}v$version/$name".takeIf { PUBLISHED.matches(version) && isPlainName(name) }

        private val PUBLISHED = Regex("[0-9]+\\.[0-9]+\\.[0-9]+(-nightly\\.[0-9]+)?")

        /** A file name to save under: plain characters only, never a path. */
        internal fun isPlainName(name: String): Boolean =
            name.isNotEmpty() && name.length <= 128 && ".." !in name && name.all { it.isLetterOrDigit() && it.code < 128 || it in "-._" }

        /**
         * The feed if it's one for `channel`: its schema, channel and version match,
         * and its files only point at the project's release downloads with a
         * SHA-256 each; files that don't are dropped. Throws otherwise.
         */
        internal fun checkedFeed(feed: JSONObject, channel: Channel): JSONObject {
            if (feed.optInt("schema") != FEED_SCHEMA) throw IOException("feed schema ${feed.optInt("schema")}")
            if (Channel.parse(feed.optString("channel")) != channel) throw IOException("not the ${channel.key} feed")
            val version = feed.getString("version")
            if (version.length > 64 || compareVersions(version, "0.0.0") == null || channelOf(version) != channel) {
                throw IOException("not a ${channel.key} build: $version")
            }
            val notes = feed.optString("notes")
            if (PROJECTS.none { notes.startsWith(it) }) feed.put("notes", "${PROJECTS[0]}releases")
            val files = feed.getJSONArray("files")
            val kept = org.json.JSONArray()
            for (i in 0 until files.length()) {
                val file = files.optJSONObject(i) ?: continue
                val url = file.optString("url")
                val hash = file.optString("sha256").lowercase()
                if (isPlainName(file.optString("name")) && isReleaseDownload(url) && hash.length == 64 && hash.all { it in "0123456789abcdef" }
                ) {
                    kept.put(file.put("sha256", hash))
                }
            }
            return feed.put("files", kept)
        }

        private fun isReleaseDownload(url: String): Boolean =
            PROJECTS.any { url.startsWith("${it}releases/download/") } && ".." !in url

        /** The stamp in a feed: whole, non-negative seconds only, anything else counts as missing. */
        internal fun stampOf(feed: JSONObject): Stamp {
            fun seconds(value: Any?): Long? = when (value) {
                is Int -> value.toLong()
                is Long -> value
                else -> null
            }?.takeIf { it >= 0 }
            return Stamp(seconds(feed.opt("seq")), seconds(feed.opt("signed_at")))
        }

        internal fun maxAgeSeconds(channel: Channel): Long = if (channel == Channel.Stable) STABLE_MAX_AGE else NIGHTLY_MAX_AGE

        /**
         * Judges a stamp against the highest `seq` taken for the channel before, at
         * `now`. Once a stamped feed has been taken, a feed without a `seq` is
         * refused as older than [highest]; before that, an unstamped feed still
         * passes. A clock behind the signer's makes nothing stale.
         */
        internal fun freshness(stamp: Stamp, highest: Long?, now: Long, maxAge: Long): Freshness {
            if (highest != null) {
                val seq = stamp.seq ?: return Freshness.Replayed(0L, highest)
                if (seq < highest) return Freshness.Replayed(seq, highest)
            }
            val signedAt = stamp.signedAt ?: return Freshness.Fresh
            return if (now - signedAt > maxAge) Freshness.Stale((now - signedAt) / DAY_SECONDS) else Freshness.Fresh
        }

        /** The channel's highest `seq` after a feed that wasn't a replay. */
        internal fun highestAfter(stamp: Stamp, highest: Long?): Long? = when {
            stamp.seq == null -> highest
            highest == null -> stamp.seq
            else -> maxOf(stamp.seq, highest)
        }

        /**
         * The feed's build as an update, if it's newer than `current` and has an APK: the one
         * for the first of the phone's [abis] that has its own (`Nectarlink-1.2.3-android-arm64-v8a.apk`,
         * about half the size), else the one for every phone (`Nectarlink-1.2.3-android.apk`).
         */
        internal fun feedUpdate(feed: JSONObject, current: String, abis: List<String> = emptyList()): Update? {
            val version = feed.getString("version")
            if (!isNewer(version, current)) return null
            val files = feed.getJSONArray("files")
            val byEnding = (abis.map { "-android-$it.apk" } + "-android.apk")
            val listed = (0 until files.length()).map { files.getJSONObject(it) }
                .filter { it.getString("name").startsWith("Nectarlink-") }
            val apk = byEnding.firstNotNullOfOrNull { ending -> listed.firstOrNull { it.getString("name").endsWith(ending) } }
                ?: return null
            return Update(
                version = version,
                notesUrl = feed.getString("notes"),
                apkUrl = apk.getString("url"),
                apkName = apk.getString("name"),
                sha256 = apk.getString("sha256"),
                name = feed.optString("name").takeIf { it.isNotEmpty() && it.length <= 64 },
            )
        }

        private fun sha256(file: File): String {
            val digest = MessageDigest.getInstance("SHA-256")
            file.inputStream().use { input ->
                val buffer = ByteArray(256 * 1024)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    digest.update(buffer, 0, read)
                }
            }
            return digest.digest().joinToString("") { "%02x".format(it) }
        }

        /** The full size from a `Content-Range: bytes 100-199/200` header. */
        fun rangeTotal(header: String?): Long? =
            header?.substringAfterLast('/', "")?.trim()?.toLongOrNull()?.takeIf { it > 0 }

        /**
         * `1.2.3` style versions; a release is newer than its pre-releases, and
         * pre-release parts compare as semver does, numbers as numbers
         * (`1.2.3-nightly.10` is after `1.2.3-nightly.9`).
         */
        fun isNewer(candidate: String, current: String): Boolean = compareVersions(candidate, current)?.let { it > 0 } == true

        /** The order of two versions (negative, zero, positive), or null if either isn't one. */
        fun compareVersions(a: String, b: String): Int? {
            fun parse(v: String): Pair<List<Long>, String?>? {
                val plain = v.substringBefore('+')
                val pre = if ('-' in plain) plain.substringAfter('-').ifEmpty { return null } else null
                val numbers = plain.substringBefore('-').split('.').map { it.toLongOrNull() ?: return null }
                if (numbers.size !in 2..3) return null
                return (numbers + List(3 - numbers.size) { 0L }) to pre
            }
            fun comparePre(x: String, y: String): Int {
                val xs = x.split('.')
                val ys = y.split('.')
                for (i in 0 until minOf(xs.size, ys.size)) {
                    val xn = xs[i].toLongOrNull()
                    val yn = ys[i].toLongOrNull()
                    val order = when {
                        xn != null && yn != null -> xn.compareTo(yn)
                        xn != null -> -1
                        yn != null -> 1
                        else -> xs[i].compareTo(ys[i])
                    }
                    if (order != 0) return order
                }
                return xs.size.compareTo(ys.size)
            }
            val (an, ap) = parse(a) ?: return null
            val (bn, bp) = parse(b) ?: return null
            for (i in 0..2) if (an[i] != bn[i]) return an[i].compareTo(bn[i])
            return when {
                ap == null && bp == null -> 0
                ap == null -> 1
                bp == null -> -1
                else -> comparePre(ap, bp)
            }
        }

        /** The nightly build number of `1.2.3-nightly.N`. */
        fun nightlyBuild(version: String): Int? {
            val pre = version.substringBefore('+').substringAfter('-', "")
            if (!pre.startsWith("nightly.")) return null
            return pre.removePrefix("nightly.").toIntOrNull()
        }
    }
}
