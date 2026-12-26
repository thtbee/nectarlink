// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.ContextCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaPlayer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/**
 * What plays on a paired PC, in Android's own media controls (the
 * notification shade and Quick Settings player): a media session that
 * stands for the PC's player, and its notification. What the user presses
 * goes to the PC through [send]; the PC's new state comes back as an update.
 * When [showNotification] is off, the notification and media session stay
 * hidden while in-app Now playing, widgets, and artwork color keep updating.
 *
 * While a PC player plays, [showNotification] is on, and [volumeKeys] is on,
 * the session's volume is the PC's: Android then sends the phone's volume buttons
 * to it, and [setPcAudio] passes them on, marked as the buttons so a Windows PC
 * shows its volume pop-up (#643). Not while the phone plays something itself
 * ([phonePlaying]), or that PC's own sound ([phoneIsSpeaker], #1641): the
 * buttons are the phone's then (#643).
 *
 * Applies snapshots in arrival order and decodes artwork off the main thread.
 */
class PcMedia(
    context: Context,
    private val scope: CoroutineScope,
    private val onSeedColorChanged: () -> Unit = {},
    private val setPcAudio: (pc: String, volume: Int?, muted: Boolean?, keys: Boolean) -> Unit = { _, _, _, _ -> },
    private val send: (pc: String, player: String, action: MediaAction, position: ULong?) -> Unit,
) {
    private val context = context.applicationContext
    private val main = Handler(Looper.getMainLooper())

    /** Players per PC, in the PC's order, and the PCs' names. */
    private val players = linkedMapOf<String, List<MediaPlayer>>()
    private val names = mutableMapOf<String, String>()
    /** Decoded artwork and seed color by PC and key (artwork arrives once per key). */
    private val art = object : LinkedHashMap<String, Pair<Bitmap, UInt?>>(8, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Pair<Bitmap, UInt?>>) = size > 8
    }

    @androidx.compose.runtime.Immutable
    data class Summary(
        val playerId: String,
        val title: String,
        val subtitle: String,
        val playing: Boolean,
        val artwork: Bitmap?,
        val canPrevious: Boolean = true,
        val canNext: Boolean = true,
    )

    @Volatile
    var activeSeedColor: UInt? = null
        private set

    private val _playing = MutableStateFlow<Map<String, Boolean>>(emptyMap())

    /** Whether each PC player plays, by "pc/player" (for Play on phone's controls). */
    val playing: StateFlow<Map<String, Boolean>> = _playing

    /**
     * Where a PC player is in what it plays: [positionMs] as of [atElapsedMs]
     * (`SystemClock.elapsedRealtime`), moving on while [playing].
     */
    data class Timeline(
        val positionMs: Long,
        val durationMs: Long,
        val playing: Boolean,
        val canSeek: Boolean,
        val atElapsedMs: Long,
    ) {
        /** Where it is now. */
        fun positionAt(elapsedMs: Long): Long =
            (positionMs + if (playing) (elapsedMs - atElapsedMs).coerceAtLeast(0) else 0).coerceIn(0, durationMs)
    }

    private val _timelines = MutableStateFlow<Map<String, Timeline>>(emptyMap())

    /** Each PC player's [Timeline] that has one, by "pc/player" (Play on phone's seek bar). */
    val timelines: StateFlow<Map<String, Timeline>> = _timelines

    private val _summaries = MutableStateFlow<Map<String, Summary>>(emptyMap())
    val summaries: StateFlow<Map<String, Summary>> = _summaries

    /** One of a PC's players, for the media center (#536). */
    @androidx.compose.runtime.Immutable
    data class Player(
        val pc: String,
        val pcName: String,
        val player: MediaPlayer,
        val artwork: Bitmap?,
        /** `SystemClock.elapsedRealtime` when [player]'s position was right. */
        val atElapsedMs: Long,
    )

    private val _all = MutableStateFlow<List<Player>>(emptyList())

    /** Every PC's players, playing ones first (#536). */
    val all: StateFlow<List<Player>> = _all

    private data class Snapshot(val pc: String, val name: String, val players: List<MediaPlayer>)
    private val updates = Channel<Snapshot>(Channel.UNLIMITED)

    init {
        // The Rust listener delivers snapshots and disconnects in order. Keep
        // that order even when an earlier snapshot takes longer to decode.
        scope.launch(Dispatchers.Default) {
            for (update in updates) applyUpdate(update.pc, update.name, update.players)
        }
    }

    private var session: MediaSession? = null
    private var shown: Pair<String, MediaPlayer>? = null
    /** What the notification shows now; null while there's none. */
    private var posted: NotificationLook? = null

    /** Each PC's master volume, for the PCs whose volume this phone may set. */
    private var levels: Map<String, PcLevel> = emptyMap()
    private var volumeKeys = true
    private var showNotification = true
    /** The PC the session's volume stands for, while it does. */
    private var remote: PcVolume? = null

    /** A PC's master volume (`0..=100`) and mute. */
    data class PcLevel(val volume: Int, val muted: Boolean)

    internal enum class RenderAction {
        HideAll,
        HideNotification,
        ShowNotification,
    }

    private val stalePauseTimeout = Runnable { hide() }

    private val callback = object : MediaSession.Callback() {
        override fun onPlay() = command(MediaAction.PLAY)
        override fun onPause() = command(MediaAction.PAUSE)
        override fun onSkipToNext() = command(MediaAction.NEXT)
        override fun onSkipToPrevious() = command(MediaAction.PREVIOUS)
        override fun onSeekTo(pos: Long) = command(MediaAction.SEEK, pos.coerceAtLeast(0).toULong())
    }

    /** A PC's players changed (empty: nothing plays there, or it's offline). */
    fun update(pc: String, pcName: String, list: List<MediaPlayer>) {
        updates.trySend(Snapshot(pc, pcName, list))
    }

    private fun applyUpdate(pc: String, pcName: String, list: List<MediaPlayer>) {
        val decoded = list.mapNotNull { player ->
            val key = player.artKey ?: return@mapNotNull null
            val bytes = player.art ?: return@mapNotNull null
            val cacheKey = "$pc/$key"
            // Already decoded: put the same entry back (no decode, and an eviction
            // before the post below can't leave this player without its artwork).
            synchronized(art) { art[cacheKey] }?.let { return@mapNotNull cacheKey to it }
            val bmp = decodeArtwork(bytes) ?: return@mapNotNull null
            cacheKey to (bmp to extractArtworkSeedColor(bmp, cacheKey))
        }
        main.post {
            names[pc] = pcName
            synchronized(art) {
                for ((cacheKey, entry) in decoded) {
                    art[cacheKey] = entry
                }
            }
            if (list.isEmpty()) players.remove(pc) else players[pc] = list
            _playing.value = players.flatMap { (id, all) -> all.map { "$id/${it.id}" to it.playing } }.toMap()
            val now = android.os.SystemClock.elapsedRealtime()
            _timelines.value = players.flatMap { (id, all) ->
                all.mapNotNull { p ->
                    val duration = p.duration?.toLong()?.takeIf { it > 0 } ?: return@mapNotNull null
                    "$id/${p.id}" to Timeline(
                        positionMs = (p.position?.toLong() ?: 0).coerceIn(0, duration),
                        durationMs = duration,
                        playing = p.playing,
                        canSeek = MediaAction.SEEK in p.actions,
                        atElapsedMs = now,
                    )
                }
            }.toMap()
            _all.value = players.flatMap { (id, all) ->
                all.map { p ->
                    Player(
                        pc = id,
                        pcName = names[id].orEmpty(),
                        // Without the artwork bytes: decoded once above.
                        player = p.copy(art = null),
                        artwork = p.artKey?.let { synchronized(art) { art["$id/$it"]?.first } },
                        atElapsedMs = now,
                    )
                }
            }.sortedByDescending { it.player.playing }
            render()
        }
    }

    /** The volume of each PC this phone may set (from its deck state). */
    fun levels(levels: Map<String, PcLevel>) = main.post {
        if (levels == this.levels) return@post
        this.levels = levels
        session?.let { route(it) }
    }

    /** Whether something plays on the phone itself: its volume buttons stay its own then. */
    private var phonePlaying = false

    /** Something on the phone started or stopped playing (#643). */
    fun phonePlaying(playing: Boolean) = main.post {
        if (playing == phonePlaying) return@post
        phonePlaying = playing
        session?.let { route(it) }
    }

    /** Whether a PC's sound plays on this phone (Phone as speaker, #1641). */
    private var phoneIsSpeaker = false

    /** A PC's sound started or stopped playing on this phone. */
    fun phoneIsSpeaker(playing: Boolean) = main.post {
        if (playing == phoneIsSpeaker) return@post
        phoneIsSpeaker = playing
        session?.let { route(it) }
    }

    /** Whether the volume buttons may set a playing PC's volume (Settings). */
    fun volumeKeys(enabled: Boolean) = main.post {
        if (enabled == volumeKeys) return@post
        volumeKeys = enabled
        session?.let { route(it) }
    }

    /** Whether PC media appears in Android's notifications and media controls (Settings). */
    fun showNotification(enabled: Boolean) = main.post {
        if (enabled == showNotification) return@post
        showNotification = enabled
        if (enabled) render() else hideNotification(cancelExisting = true)
    }

    /** Asks the PC [pc]'s [player] to [action] (Play on phone's controls). */
    fun command(pc: String, player: String, action: MediaAction) = send(pc, player, action, null)

    /** Asks the PC [pc]'s [player] to go to [positionMs] (Play on phone's seek bar). */
    fun seek(pc: String, player: String, positionMs: Long) =
        send(pc, player, MediaAction.SEEK, positionMs.coerceAtLeast(0).toULong())

    private fun command(action: MediaAction, position: ULong? = null) {
        val (pc, player) = shown ?: return
        send(pc, player.id, action, position)
    }

    private fun summary(pc: String, player: MediaPlayer): Summary {
        val pcName = names[pc].orEmpty().ifBlank { context.getString(R.string.your_pc) }
        val cleanApp = sanitizeAppName(player.app)
        val cleanTitle = player.title?.trim()?.takeIf { it.isNotEmpty() } ?: cleanApp.ifEmpty { pcName }
        val cleanArtist = player.artist?.let(::sanitizeArtistLabel)?.takeIf {
            it.isNotEmpty() && !it.equals(cleanApp, ignoreCase = true) && !it.equals(cleanTitle, ignoreCase = true)
        }
        val titleAlreadyMentionsApp = cleanApp.isNotEmpty() &&
            cleanTitle.endsWith(" on $cleanApp", ignoreCase = true)
        val where = if (cleanApp.isEmpty() ||
            titleAlreadyMentionsApp ||
            cleanApp.equals("Browser", ignoreCase = true) ||
            cleanApp.equals("Media", ignoreCase = true)
        ) {
            pcName
        } else {
            context.getString(R.string.media_on, cleanApp, pcName)
        }
        val subtitleLine = listOfNotNull(cleanArtist, where).distinct().joinToString(" · ")

        return Summary(
            playerId = player.id,
            title = cleanTitle,
            subtitle = subtitleLine,
            playing = player.playing,
            artwork = player.artKey?.let { synchronized(art) { art["$pc/$it"]?.first } },
            // An empty list is a PC that doesn't say: offer both, as before.
            canPrevious = player.actions.isEmpty() || MediaAction.PREVIOUS in player.actions,
            canNext = player.actions.isEmpty() || MediaAction.NEXT in player.actions,
        )
    }

    private fun render() {
        main.removeCallbacks(stalePauseTimeout)
        val preferred = players.mapValues { (_, list) -> list.firstOrNull { it.playing } ?: list.first() }
        val nextSummaries = preferred.mapValues { (pc, player) -> summary(pc, player) }
        if (_summaries.value != nextSummaries) {
            _summaries.value = nextSummaries
            scope.launch(Dispatchers.IO) {
                app.nectarlink.android.widget.Widgets.refreshAll(context)
            }
        }

        val first = preferred.entries.firstOrNull { it.value.playing } ?: preferred.entries.firstOrNull()
        val action = renderAction(hasPlayer = first != null, showNotification = showNotification)
        if (first == null || action == RenderAction.HideAll) return hide()
        val (pc, player) = first
        val nextSeed = player.artKey?.let { synchronized(art) { art["$pc/$it"]?.second } }
        if (activeSeedColor != nextSeed) {
            activeSeedColor = nextSeed
            onSeedColorChanged()
        }
        if (action == RenderAction.HideNotification) return hideNotification()
        shown = pc to player
        val session = session ?: MediaSession(context, "NectarLink PC media").also {
            it.setCallback(callback, main)
            it.setSessionActivity(openApp())
            session = it
        }
        val summary = nextSummaries.getValue(pc)
        val cleanTitle = summary.title
        val subtitleLine = summary.subtitle
        val picture = summary.artwork

        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, cleanTitle)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, subtitleLine)
                .putString(MediaMetadata.METADATA_KEY_ALBUM, player.album)
                .apply { player.duration?.let { putLong(MediaMetadata.METADATA_KEY_DURATION, it.toLong()) } }
                .apply { picture?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }
                .build(),
        )
        var actions = 0L
        if (MediaAction.PLAY in player.actions) actions = actions or PlaybackState.ACTION_PLAY
        if (MediaAction.PAUSE in player.actions) actions = actions or PlaybackState.ACTION_PAUSE
        if (MediaAction.PLAY in player.actions && MediaAction.PAUSE in player.actions) {
            actions = actions or PlaybackState.ACTION_PLAY_PAUSE
        }
        if (MediaAction.NEXT in player.actions) actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
        if (MediaAction.PREVIOUS in player.actions) actions = actions or PlaybackState.ACTION_SKIP_TO_PREVIOUS
        if (MediaAction.SEEK in player.actions) actions = actions or PlaybackState.ACTION_SEEK_TO
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(actions)
                .setState(
                    if (player.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                    player.position?.toLong() ?: PlaybackState.PLAYBACK_POSITION_UNKNOWN,
                    if (player.playing) 1f else 0f,
                    SystemClock.elapsedRealtime(),
                )
                .build(),
        )
        route(session)
        session.isActive = true
        // The session above carries the position; the notification is posted
        // again only when what it shows changes (#1101).
        val look = NotificationLook.of(pc, player, cleanTitle, subtitleLine, picture != null)
        if (look != posted && post(notification(session, player, cleanTitle, subtitleLine, picture))) {
            posted = look
        }
        if (!player.playing) {
            main.postDelayed(stalePauseTimeout, 600_000L)
        }
    }

    /**
     * Gives the session the shown PC's volume while that PC plays, its volume
     * is known and nothing plays on the phone, and the phone's media volume
     * otherwise.
     */
    private fun route(session: MediaSession) {
        val (pc, player) = shown ?: return
        val level = levels[pc]?.takeIf {
            shouldRouteVolumeKeys(
                showNotification = showNotification,
                volumeKeys = volumeKeys,
                pcPlaying = player.playing,
                phonePlaying = phonePlaying,
                phoneIsSpeaker = phoneIsSpeaker,
            )
        }
        if (level == null) {
            if (remote != null) {
                remote = null
                session.setPlaybackToLocal(
                    AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build(),
                )
            }
            return
        }
        val current = remote
        if (current != null && current.pc == pc) {
            current.show(level)
            return
        }
        remote = PcVolume(pc, level).also(session::setPlaybackToRemote)
    }

    /** The PC [pc]'s master volume as Android's volume controls see it, in [VOLUME_STEPS]. */
    private inner class PcVolume(val pc: String, private var level: PcLevel) :
        VolumeProvider(VOLUME_CONTROL_ABSOLUTE, VOLUME_STEPS, toSteps(level.volume)) {

        /** When the volume keys or the volume panel last moved it. */
        private var touchedAt = 0L

        fun show(level: PcLevel) {
            this.level = level
            currentVolume = toSteps(level.volume)
        }

        override fun onSetVolumeTo(volume: Int) {
            main.post {
                val to = volume.coerceIn(0, VOLUME_STEPS)
                val now = SystemClock.elapsedRealtime()
                if (isStrayJump(currentVolume, to, now - touchedAt)) {
                    // Put the phone's volume panel back on the PC's real level.
                    show(level)
                    return@post
                }
                touchedAt = now
                set(to, null, keys = false)
            }
        }

        override fun onAdjustVolume(direction: Int) {
            main.post {
                touchedAt = SystemClock.elapsedRealtime()
                when (direction) {
                    AudioManager.ADJUST_TOGGLE_MUTE -> set(null, !level.muted, keys = true)
                    AudioManager.ADJUST_MUTE -> set(null, true, keys = true)
                    AudioManager.ADJUST_UNMUTE -> set(null, false, keys = true)
                    AudioManager.ADJUST_SAME -> {}
                    // Turning it up unmutes it, as the PC's own keys do.
                    else -> set(
                        (currentVolume + direction.coerceIn(-1, 1)).coerceIn(0, VOLUME_STEPS),
                        if (direction > 0 && level.muted) false else null,
                        keys = true,
                    )
                }
            }
        }

        /** [keys]: the volume buttons, not the volume panel's slider. */
        private fun set(steps: Int?, muted: Boolean?, keys: Boolean) {
            if (remote !== this) return
            val volume = steps?.let { it * 100 / VOLUME_STEPS }
            show(PcLevel(volume ?: level.volume, muted ?: level.muted))
            setPcAudio(pc, volume, muted, keys)
        }
    }

    /** Releases the media session and cancels the notification, keeping in-app state and artwork color. */
    private fun hideNotification(cancelExisting: Boolean = false) {
        main.removeCallbacks(stalePauseTimeout)
        val hadActive = session != null || shown != null
        shown = null
        posted = null
        remote = null
        session?.run {
            isActive = false
            release()
        }
        session = null
        if (hadActive || cancelExisting) {
            context.getSystemService(NotificationManager::class.java)?.cancel(NOTIFICATION_TAG, NOTIFICATION_ID)
        }
    }

    private fun hide() {
        hideNotification(cancelExisting = true)
        if (activeSeedColor != null) {
            activeSeedColor = null
            onSeedColorChanged()
        }
    }

    private fun notification(
        session: MediaSession,
        player: MediaPlayer,
        cleanTitle: String,
        subtitleLine: String,
        picture: Bitmap?,
    ): Notification {
        val buttons = buildList {
            if (MediaAction.PREVIOUS in player.actions) add(button(R.drawable.ic_skip_previous, R.string.media_previous, MediaAction.PREVIOUS))
            if (player.playing && MediaAction.PAUSE in player.actions) add(button(R.drawable.ic_pause, R.string.media_pause, MediaAction.PAUSE))
            if (!player.playing && MediaAction.PLAY in player.actions) add(button(R.drawable.ic_play, R.string.media_play, MediaAction.PLAY))
            if (MediaAction.NEXT in player.actions) add(button(R.drawable.ic_skip_next, R.string.media_next, MediaAction.NEXT))
        }
        return Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(cleanTitle)
            .setContentText(subtitleLine)
            .setLargeIcon(picture)
            .setContentIntent(openApp())
            .setOngoing(player.playing)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .apply { buttons.forEach(::addAction) }
            .setStyle(
                Notification.MediaStyle()
                    .setMediaSession(session.sessionToken)
                    .setShowActionsInCompactView(*buttons.indices.take(3).toIntArray()),
            )
            .build()
    }

    private fun button(icon: Int, label: Int, action: MediaAction): Notification.Action {
        val intent = Intent(context, CommandReceiver::class.java).putExtra(EXTRA_ACTION, action.name)
        val pending = PendingIntent.getBroadcast(
            context,
            action.ordinal,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Action.Builder(Icon.createWithResource(context, icon), context.getString(label), pending).build()
    }

    private fun openApp(): PendingIntent = PendingIntent.getActivity(
        context,
        0,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        PendingIntent.FLAG_IMMUTABLE,
    )

    /** Posts the notification; false when it can't be. */
    internal fun post(notification: Notification): Boolean {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            return false
        }
        return runCatching {
            val manager = context.getSystemService(NotificationManager::class.java) ?: return false
            createChannel(context, manager)
            manager.notify(NOTIFICATION_TAG, NOTIFICATION_ID, notification)
        }.isSuccess
    }

    /** The notification's buttons on Android 12 and earlier (later ones use the session), plus widget controls. */
    class CommandReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val action = intent.getStringExtra(EXTRA_ACTION)?.let { name -> MediaAction.entries.find { it.name == name } } ?: return
            (context.applicationContext as NectarlinkApplication).core.pcMedia.pressed(action)
        }
    }

    /** A button in the notification or widget. */
    internal fun pressed(action: MediaAction) = main.post { command(action) }

    /**
     * What the PC media notification shows: the player, its words and
     * artwork, whether it plays, and its buttons. Not where it is in what it
     * plays: the media session carries that.
     */
    internal data class NotificationLook(
        val pc: String,
        val player: String,
        val title: String,
        val subtitle: String,
        val artKey: String?,
        val hasArt: Boolean,
        val playing: Boolean,
        val actions: Set<MediaAction>,
    ) {
        companion object {
            fun of(pc: String, player: MediaPlayer, title: String, subtitle: String, hasArt: Boolean) = NotificationLook(
                pc = pc,
                player = player.id,
                title = title,
                subtitle = subtitle,
                artKey = player.artKey,
                hasArt = hasArt,
                playing = player.playing,
                actions = player.actions.toSet(),
            )
        }
    }

    companion object {
        internal const val CHANNEL = "pc_media"
        private const val NOTIFICATION_TAG = "pc_media"
        private const val NOTIFICATION_ID = 1
        const val EXTRA_ACTION = "action"

        /** Steps of the PC's volume on the phone: each button press moves it 4%. */
        internal const val VOLUME_STEPS = 25

        /** Steps a volume may rise in one go without the user just before (#643). */
        internal const val MAX_JUMP = 6

        /** What [render] should do with the media session and notification. */
        internal fun renderAction(hasPlayer: Boolean, showNotification: Boolean): RenderAction = when {
            !hasPlayer -> RenderAction.HideAll
            !showNotification -> RenderAction.HideNotification
            else -> RenderAction.ShowNotification
        }

        /**
         * Whether Android's volume buttons should route to the shown PC. Not
         * while the PC's sound plays here: it's sent as the PC's programs
         * play it, whatever the PC's volume, so only the phone's own volume
         * makes it louder or quieter (#1641).
         */
        internal fun shouldRouteVolumeKeys(
            showNotification: Boolean,
            volumeKeys: Boolean,
            pcPlaying: Boolean,
            phonePlaying: Boolean,
            phoneIsSpeaker: Boolean = false,
        ): Boolean = showNotification && volumeKeys && pcPlaying && !phonePlaying && !phoneIsSpeaker

        /** How recent a volume key or panel drag makes a bigger rise the user's own. */
        internal const val TOUCH_MS = 1_500L

        /**
         * Whether setting the PC's volume [from] steps [to] steps, [sinceTouchMs]
         * after the volume keys or panel last moved it, is a stray jump to
         * leave alone: a rise of more than [MAX_JUMP] steps out of nowhere.
         * HyperOS sets full volume when an app opens, and that reached the
         * PC as if the user had turned it up (#643). Lowering always goes through.
         */
        internal fun isStrayJump(from: Int, to: Int, sinceTouchMs: Long): Boolean =
            to - from > MAX_JUMP && sinceTouchMs > TOUCH_MS

        /** A PC volume (`0..=100`) as the nearest step. */
        internal fun toSteps(volume: Int): Int = ((volume.coerceIn(0, 100) * VOLUME_STEPS + 50) / 100)

        /** Artwork is decoded to about this many pixels on its longer side, plenty for a notification. */
        private const val ART_PX = 512

        /** The power-of-two sample size that brings a `width` x `height` image down to about [ART_PX]. */
        internal fun artSampleSize(width: Int, height: Int): Int {
            var sample = 1
            while (maxOf(width, height) / (sample * 2) >= ART_PX) sample *= 2
            return sample
        }

        /**
         * Decodes the PC's artwork small, whatever size it claims: a small file can
         * describe a huge image, which decoded in full would run the app out of memory.
         */
        private fun decodeArtwork(bytes: ByteArray): Bitmap? {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            val options = BitmapFactory.Options().apply { inSampleSize = artSampleSize(bounds.outWidth, bounds.outHeight) }
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        }

        private fun isOpaqueHexOrAumid(s: String): Boolean {
            val trimmed = s.trim()
            if (trimmed.isEmpty()) return true
            if (trimmed.startsWith("_crx_", ignoreCase = true)) return true
            return trimmed.length >= 8 &&
                trimmed.any { it in '0'..'9' } &&
                trimmed.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' || it == '-' || it == '_' }
        }

        /**
         * Strips raw Windows AUMID hex hashes (like `F0DC299D809B9700`), GUIDs,
         * or package suffixes from application identifiers so Android notifications never show random hex strings.
         */
        internal fun sanitizeAppName(raw: String?): String {
            val trimmed = raw?.trim().orEmpty()
            if (trimmed.isEmpty()) return ""
            val head = trimmed.substringBefore('!').substringAfterLast('\\').substringAfterLast('/').trim()
            if (head.isEmpty()) return ""
            val lower = head.lowercase()
            if (lower.startsWith("308046b0af4a39cb") || lower.contains("firefox")) return "Firefox"
            if (isOpaqueHexOrAumid(head)) return ""
            return when {
                lower.contains("chrome") -> "Chrome"
                lower.contains("msedge") || lower == "edge" -> "Edge"
                lower.contains("brave") -> "Brave"
                lower.contains("vivaldi") -> "Vivaldi"
                lower.contains("opera") -> "Opera"
                lower.contains("spotify") -> "Spotify"
                else -> head.removeSuffix(".exe").removeSuffix(".EXE")
            }
        }

        /**
         * Strips raw Windows AUMID hex hashes or GUIDs that sometimes leak into `artist`
         * without corrupting legitimate artist names like `"AC/DC"`, `"Panic! At The Disco"`, or `"Chromeo"`.
         */
        internal fun sanitizeArtistLabel(raw: String?): String {
            val trimmed = raw?.trim().orEmpty()
            if (trimmed.isEmpty()) return ""
            val lower = trimmed.lowercase()
            if (lower.startsWith("308046b0af4a39cb")) return ""
            if (isOpaqueHexOrAumid(trimmed)) return ""
            return trimmed
        }

        fun createChannel(context: Context) {
            createChannel(context, context.getSystemService(NotificationManager::class.java) ?: return)
        }

        internal fun createChannel(context: Context, manager: NotificationManager) {
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL, context.getString(R.string.channel_pc_media), NotificationManager.IMPORTANCE_LOW)
                    .apply { setShowBadge(false) },
            )
        }
    }
}
