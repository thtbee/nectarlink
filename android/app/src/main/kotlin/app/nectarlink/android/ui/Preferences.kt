// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import app.nectarlink.android.core.StartEmptyKind
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.android.ui.theme.normalizeHomeCardHex
import app.nectarlink.android.ui.walkthrough.WalkthroughPersistence
import app.nectarlink.android.ui.walkthrough.WalkthroughStep
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

internal const val DEFAULT_SCREEN_RESOLUTION = 720
internal const val DEFAULT_SCREEN_FRAME_RATE = 30
internal val SCREEN_RESOLUTIONS = listOf(480, DEFAULT_SCREEN_RESOLUTION, 1080, 1440)
internal val SCREEN_FRAME_RATES = listOf(15, DEFAULT_SCREEN_FRAME_RATE, 60, 90)

/** The app's preferences, saved on the phone and observable. */
@androidx.compose.runtime.Stable
class Preferences(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("appearance", Context.MODE_PRIVATE)
    private val _appearance = MutableStateFlow(load(context.applicationContext))
    val appearance: StateFlow<Appearance> = _appearance.asStateFlow()

    private val _touchpadSensitivity = MutableStateFlow(prefs.getFloat(TOUCHPAD_SENSITIVITY, 1.0f).coerceIn(0.4f, 3.0f))
    val touchpadSensitivity: StateFlow<Float> = _touchpadSensitivity.asStateFlow()

    private val _screenResolution = MutableStateFlow(
        prefs.getInt(SCREEN_RESOLUTION, DEFAULT_SCREEN_RESOLUTION)
            .takeIf { it in SCREEN_RESOLUTIONS } ?: DEFAULT_SCREEN_RESOLUTION,
    )
    val screenResolution: StateFlow<Int> = _screenResolution.asStateFlow()

    private val _screenFrameRate = MutableStateFlow(
        prefs.getInt(SCREEN_FRAME_RATE, DEFAULT_SCREEN_FRAME_RATE)
            .takeIf { it in SCREEN_FRAME_RATES } ?: DEFAULT_SCREEN_FRAME_RATE,
    )
    val screenFrameRate: StateFlow<Int> = _screenFrameRate.asStateFlow()

    private val _suggestClipboardActions = MutableStateFlow(prefs.getBoolean(SUGGEST_CLIPBOARD_ACTIONS, true))
    val suggestClipboardActions: StateFlow<Boolean> = _suggestClipboardActions.asStateFlow()

    private val _pcMediaNotification = MutableStateFlow(prefs.getBoolean(PC_MEDIA_NOTIFICATION, true))
    val pcMediaNotification: StateFlow<Boolean> = _pcMediaNotification.asStateFlow()

    private val _volumeKeysControlPc = MutableStateFlow(prefs.getBoolean(VOLUME_KEYS_CONTROL_PC, true))
    val volumeKeysControlPc: StateFlow<Boolean> = _volumeKeysControlPc.asStateFlow()

    private val _pauseMediaOnPcSoundStop = MutableStateFlow(prefs.getBoolean(PAUSE_MEDIA_ON_PC_SOUND_STOP, true))
    val pauseMediaOnPcSoundStop: StateFlow<Boolean> = _pauseMediaOnPcSoundStop.asStateFlow()

    private val _pcSoundBufferMs = MutableStateFlow(pcSoundBufferMs(context))
    val pcSoundBufferMs: StateFlow<Int> = _pcSoundBufferMs.asStateFlow()

    private val _quietWhileUsingPc = MutableStateFlow(prefs.getBoolean(QUIET_WHILE_USING_PC, false))
    val quietWhileUsingPc: StateFlow<Boolean> = _quietWhileUsingPc.asStateFlow()

    private val _hideFromRecents = MutableStateFlow(prefs.getBoolean(HIDE_FROM_RECENTS, false))
    val hideFromRecents: StateFlow<Boolean> = _hideFromRecents.asStateFlow()

    private val _backgroundServiceEnabled = MutableStateFlow(prefs.getBoolean(BACKGROUND_SERVICE_ENABLED, true))
    val backgroundServiceEnabled: StateFlow<Boolean> = _backgroundServiceEnabled.asStateFlow()

    private val _selectedHomeDeviceId = MutableStateFlow(
        prefs.getString(SELECTED_HOME_DEVICE_ID, null)?.takeIf { it.isNotBlank() },
    )
    val selectedHomeDeviceId: StateFlow<String?> = _selectedHomeDeviceId.asStateFlow()

    private val preferenceChangeListener =
        android.content.SharedPreferences.OnSharedPreferenceChangeListener { _, key -> reload(key) }

    init {
        prefs.registerOnSharedPreferenceChangeListener(preferenceChangeListener)
    }

    /**
     * Shows what [key] was changed to outside this object: by a tile, or by importing
     * another phone's settings ([app.nectarlink.android.settings.SettingsImport]).
     */
    private fun reload(key: String?) {
        when (key) {
            BACKGROUND_SERVICE_ENABLED -> _backgroundServiceEnabled.value = prefs.getBoolean(key, true)
            THEME, MODE, SEED, DYNAMIC, AMOLED, COMB_MOTION, HOME_CARD_SEED, DIRECTION ->
                _appearance.value = load(appContext)
            TOUCHPAD_SENSITIVITY -> _touchpadSensitivity.value = prefs.getFloat(key, 1.0f).coerceIn(0.4f, 3.0f)
            SCREEN_RESOLUTION -> _screenResolution.value =
                prefs.getInt(key, DEFAULT_SCREEN_RESOLUTION).takeIf { it in SCREEN_RESOLUTIONS } ?: DEFAULT_SCREEN_RESOLUTION
            SCREEN_FRAME_RATE -> _screenFrameRate.value =
                prefs.getInt(key, DEFAULT_SCREEN_FRAME_RATE).takeIf { it in SCREEN_FRAME_RATES } ?: DEFAULT_SCREEN_FRAME_RATE
            SUGGEST_CLIPBOARD_ACTIONS -> _suggestClipboardActions.value = prefs.getBoolean(key, true)
            PC_MEDIA_NOTIFICATION -> _pcMediaNotification.value = prefs.getBoolean(key, true)
            VOLUME_KEYS_CONTROL_PC -> _volumeKeysControlPc.value = prefs.getBoolean(key, true)
            PAUSE_MEDIA_ON_PC_SOUND_STOP -> _pauseMediaOnPcSoundStop.value = prefs.getBoolean(key, true)
            PC_SOUND_BUFFER_MS -> _pcSoundBufferMs.value = pcSoundBufferMs(appContext)
            QUIET_WHILE_USING_PC -> _quietWhileUsingPc.value = prefs.getBoolean(key, false)
            HIDE_FROM_RECENTS -> _hideFromRecents.value = prefs.getBoolean(key, false)
        }
    }

    /**
     * The invitation to try Hive shows until it's answered, and again once
     * a new release line arrives (0.1 to 0.2), not after every nightly or
     * patch: it remembers the line that answered it. A reinstall clears it.
     */
    private val _hiveInviteShown = MutableStateFlow(
        prefs.getString(HIVE_INVITE_LINE, null) != releaseLine(app.nectarlink.android.BuildConfig.VERSION_NAME),
    )
    val hiveInviteShown: StateFlow<Boolean> = _hiveInviteShown.asStateFlow()

    fun answerHiveInvite() {
        prefs.edit { putString(HIVE_INVITE_LINE, releaseLine(app.nectarlink.android.BuildConfig.VERSION_NAME)) }
        _hiveInviteShown.value = false
    }

    /**
     * The card asking to come chat on Discord: armed by an update, at most
     * once a month, ending after joining or after three answers
     * ([CommunityInvite]). Never on a fresh install.
     */
    private val _communityInviteShown = MutableStateFlow(
        prefs.getBoolean(COMMUNITY_ARMED, false) && !prefs.getBoolean(COMMUNITY_DONE, false),
    )
    val communityInviteShown: StateFlow<Boolean> = _communityInviteShown.asStateFlow()

    /** When the app opens: once per version, after an update, arms the card if it's due. */
    fun armCommunityInvite(updated: Boolean, now: Long = System.currentTimeMillis()) {
        val version = app.nectarlink.android.BuildConfig.VERSION_CODE.toLong()
        if (prefs.getLong(COMMUNITY_VERSION, -1L) == version) return
        prefs.edit { putLong(COMMUNITY_VERSION, version) }
        val due = updated && CommunityInvite.due(
            done = prefs.getBoolean(COMMUNITY_DONE, false),
            armed = prefs.getBoolean(COMMUNITY_ARMED, false),
            count = prefs.getInt(COMMUNITY_COUNT, 0),
            lastAt = prefs.getLong(COMMUNITY_AT, 0L),
            now = now,
        )
        if (!due) return
        prefs.edit {
            putBoolean(COMMUNITY_ARMED, true)
            putLong(COMMUNITY_AT, now)
        }
        _communityInviteShown.value = true
    }

    /** Answered: joining ends it for good, and so does the third answer. */
    fun answerCommunityInvite(joined: Boolean) {
        val count = prefs.getInt(COMMUNITY_COUNT, 0) + 1
        prefs.edit {
            putBoolean(COMMUNITY_ARMED, false)
            putInt(COMMUNITY_COUNT, count)
            if (joined || count >= CommunityInvite.TIMES) putBoolean(COMMUNITY_DONE, true)
        }
        _communityInviteShown.value = false
    }

    private val _walkthrough = MutableStateFlow(loadWalkthrough())
    val walkthrough: StateFlow<WalkthroughPersistence> = _walkthrough.asStateFlow()

    private fun load(context: Context): Appearance {
        val defaults = Appearance()
        val theme = prefs.getString(THEME, null) ?: firstTheme(
            // Written each time the app opens, or by first run: there only on a phone that used the app before.
            usedBefore = prefs.contains(COMMUNITY_VERSION) || prefs.contains(WALKTHROUGH_COMPLETED) || wasUpdated(context),
        ).also { first -> prefs.edit { putString(THEME, first) } }
        return sanitizeAppearance(
            theme = theme,
            mode = prefs.getString(MODE, defaults.mode),
            seed = prefs.getString(SEED, defaults.seed),
            dynamicColor = prefs.getBoolean(DYNAMIC, defaults.dynamicColor),
            amoled = prefs.getBoolean(AMOLED, defaults.amoled),
            combMotion = prefs.getBoolean(COMB_MOTION, defaults.combMotion),
            homeCardSeed = prefs.getString(HOME_CARD_SEED, defaults.homeCardSeed),
            direction = prefs.getString(DIRECTION, defaults.direction),
        )
    }

    private fun loadWalkthrough(): WalkthroughPersistence {
        val completed = prefs.getBoolean(WALKTHROUGH_COMPLETED, false)
        val rawStep = prefs.getInt(WALKTHROUGH_STEP, 0)
        val clampedStep = rawStep.coerceIn(0, WalkthroughStep.entries.lastIndex)
        val dismissed = prefs.getBoolean(WHATS_NEW_GUIDE_DISMISSED, false)
        return WalkthroughPersistence(
            completed = completed,
            currentStepIndex = clampedStep,
            whatsNewGuideDismissed = dismissed,
        )
    }

    fun update(change: (Appearance) -> Appearance) {
        val next = sanitizeAppearance(change(_appearance.value))
        prefs.edit {
            putString(THEME, next.theme)
            putString(MODE, next.mode)
            putString(SEED, next.seed)
            putBoolean(DYNAMIC, next.dynamicColor)
            putBoolean(AMOLED, next.amoled)
            putBoolean(COMB_MOTION, next.combMotion)
            putString(HOME_CARD_SEED, next.homeCardSeed)
            putString(DIRECTION, next.direction)
        }
        _appearance.value = next
    }

    fun updateTouchpadSensitivity(sensitivity: Float) {
        val clamped = sensitivity.coerceIn(0.4f, 3.0f)
        prefs.edit { putFloat(TOUCHPAD_SENSITIVITY, clamped) }
        _touchpadSensitivity.value = clamped
    }

    fun updateScreenResolution(resolution: Int) {
        if (resolution !in SCREEN_RESOLUTIONS) return
        prefs.edit { putInt(SCREEN_RESOLUTION, resolution) }
        _screenResolution.value = resolution
    }

    fun updateScreenFrameRate(frameRate: Int) {
        if (frameRate !in SCREEN_FRAME_RATES) return
        prefs.edit { putInt(SCREEN_FRAME_RATE, frameRate) }
        _screenFrameRate.value = frameRate
    }

    fun updateSuggestClipboardActions(enabled: Boolean) {
        prefs.edit { putBoolean(SUGGEST_CLIPBOARD_ACTIONS, enabled) }
        _suggestClipboardActions.value = enabled
        if (!enabled) {
            app.nectarlink.android.links.LinkNotifications.dismissClipSuggestion(appContext)
        }
    }

    fun updatePcMediaNotification(enabled: Boolean) {
        prefs.edit { putBoolean(PC_MEDIA_NOTIFICATION, enabled) }
        _pcMediaNotification.value = enabled
        (appContext as? app.nectarlink.android.NectarlinkApplication)?.core?.pcMedia?.showNotification(enabled)
    }

    fun updateVolumeKeysControlPc(enabled: Boolean) {
        prefs.edit { putBoolean(VOLUME_KEYS_CONTROL_PC, enabled) }
        _volumeKeysControlPc.value = enabled
        (appContext as app.nectarlink.android.NectarlinkApplication).core.pcMedia.volumeKeys(enabled)
    }

    fun updatePauseMediaOnPcSoundStop(enabled: Boolean) {
        prefs.edit { putBoolean(PAUSE_MEDIA_ON_PC_SOUND_STOP, enabled) }
        _pauseMediaOnPcSoundStop.value = enabled
    }

    fun updatePcSoundBufferMs(ms: Int) {
        val value = ms.coerceIn(MIN_SOUND_BUFFER_MS, MAX_SOUND_BUFFER_MS)
        prefs.edit { putInt(PC_SOUND_BUFFER_MS, value) }
        _pcSoundBufferMs.value = value
        (appContext as app.nectarlink.android.NectarlinkApplication).core.setPcSoundBufferMs(value)
    }

    fun updateQuietWhileUsingPc(enabled: Boolean) {
        prefs.edit { putBoolean(QUIET_WHILE_USING_PC, enabled) }
        _quietWhileUsingPc.value = enabled
        app.nectarlink.android.notifications.NotificationListener.refreshHostHints()
        (appContext as? app.nectarlink.android.NectarlinkApplication)?.core?.refreshCapabilities()
    }

    fun updateHideFromRecents(hide: Boolean) {
        prefs.edit { putBoolean(HIDE_FROM_RECENTS, hide) }
        _hideFromRecents.value = hide
        applyHideFromRecents(appContext, hide)
    }

    fun updateBackgroundServiceEnabled(enabled: Boolean) {
        prefs.edit { putBoolean(BACKGROUND_SERVICE_ENABLED, enabled) }
        _backgroundServiceEnabled.value = enabled
    }

    fun updateSelectedHomeDeviceId(deviceId: String?) {
        val next = deviceId?.takeIf { it.isNotBlank() }
        if (_selectedHomeDeviceId.value == next) return
        prefs.edit {
            if (next == null) remove(SELECTED_HOME_DEVICE_ID) else putString(SELECTED_HOME_DEVICE_ID, next)
        }
        _selectedHomeDeviceId.value = next
    }

    fun updateWalkthrough(change: (WalkthroughPersistence) -> WalkthroughPersistence) {
        val current = _walkthrough.value
        val next = change(current).let {
            it.copy(currentStepIndex = it.currentStepIndex.coerceIn(0, WalkthroughStep.entries.lastIndex))
        }
        if (next == current) return
        prefs.edit {
            putBoolean(WALKTHROUGH_COMPLETED, next.completed)
            putInt(WALKTHROUGH_STEP, next.currentStepIndex)
            putBoolean(WHATS_NEW_GUIDE_DISMISSED, next.whatsNewGuideDismissed)
        }
        _walkthrough.value = next
    }

    private val appContext = context.applicationContext

    companion object {
        internal const val THEME = "theme"
        /** Set by Quit, cleared when NectarLink starts again. */
        private const val APP_QUIT = "app_quit"
        /** With [APP_QUIT]: Android's own Stop button quit it, not Quit in the app. */
        private const val ANDROID_STOPPED = "android_stopped"
        /** When Android's Stop button was last used, so each use counts once. */
        private const val ANDROID_STOP_AT = "android_stop_at"
        internal const val MODE = "mode"
        internal const val SEED = "seed"
        internal const val DYNAMIC = "dynamic_color"
        internal const val AMOLED = "amoled_black"
        internal const val COMB_MOTION = "comb_motion"
        internal const val HOME_CARD_SEED = "home_card_seed"
        internal const val DIRECTION = "direction"
        private const val HIVE_INVITE_LINE = "hive_invite_answered_line"

        /** A version's release line, major.minor: "0.1.6-nightly.14" is "0.1". */
        internal fun releaseLine(version: String): String =
            version.trim().split('.', '-', '+').take(2).joinToString(".")
        private const val COMMUNITY_VERSION = "community_invite_version"
        private const val COMMUNITY_ARMED = "community_invite_armed"
        private const val COMMUNITY_DONE = "community_invite_done"
        private const val COMMUNITY_COUNT = "community_invite_count"
        private const val COMMUNITY_AT = "community_invite_at"
        internal const val TOUCHPAD_SENSITIVITY = "touchpad_sensitivity"
        internal const val SCREEN_RESOLUTION = "pc_screen_resolution"
        internal const val SCREEN_FRAME_RATE = "pc_screen_frame_rate"
        internal const val SUGGEST_CLIPBOARD_ACTIONS = "suggest_clipboard_actions"
        /** Written up to 0.1.7; Home's layout says it now, and reads this once (HomeLayoutStore). */
        internal const val SHOW_NOW_PLAYING = "show_now_playing"
        internal const val PC_MEDIA_NOTIFICATION = "pc_media_notification"
        internal const val VOLUME_KEYS_CONTROL_PC = "volume_keys_control_pc"
        internal const val PAUSE_MEDIA_ON_PC_SOUND_STOP = "pause_media_on_pc_sound_stop"
        internal const val QUIET_WHILE_USING_PC = "quiet_while_using_pc"
        internal const val PC_SOUND_BUFFER_MS = "pc_sound_buffer_ms"
        internal const val MIN_SOUND_BUFFER_MS = 40
        internal const val MAX_SOUND_BUFFER_MS = 500
        internal const val HIDE_FROM_RECENTS = "hide_from_recents"
        internal const val BACKGROUND_SERVICE_ENABLED = "background_service_enabled"
        private const val SELECTED_HOME_DEVICE_ID = "selected_home_device_id"
        internal const val AWAY_MODE = "away_mode"
        internal const val START_EMPTY = "start_empty"
        private const val OWN_NAME = "own_name"

        /**
         * Android's backup brings this file to a new or reset phone, but never the core's folder
         * with the identity and the paired devices. So settings without that folder are a restored
         * copy, and what was about the old install goes: first run done, the phone's own name, the
         * device picked on Home, and having been quit. How the app looks and works stays. Before
         * anything reads them.
         */
        fun forgetOldPhone(context: Context) {
            if (context.noBackupFilesDir.resolve(CORE_FOLDER).exists()) return
            val prefs = context.getSharedPreferences("appearance", Context.MODE_PRIVATE)
            if (OF_ONE_PHONE.none(prefs::contains)) return
            prefs.edit { for (key in OF_ONE_PHONE) remove(key) }
        }

        /** Home shows the PC it showed, also when that was paired again under a new ID. Seen when Home is opened next. */
        fun moveHomeDevice(context: Context, replaced: Map<String, String>) {
            val prefs = context.getSharedPreferences("appearance", Context.MODE_PRIVATE)
            val shown = prefs.getString(SELECTED_HOME_DEVICE_ID, null) ?: return
            val now = app.nectarlink.android.core.movedId(shown, replaced)
            if (now != shown) prefs.edit { putString(SELECTED_HOME_DEVICE_ID, now) }
        }

        /** The core's data in [Context.getNoBackupFilesDir]: this phone's identity and pairings. */
        internal const val CORE_FOLDER = "core"

        /** The name the user gave this phone, or "" for Android's (#648). */
        fun ownName(context: Context): String =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getString(OWN_NAME, "").orEmpty()

        fun setOwnName(context: Context, name: String) {
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .edit { putString(OWN_NAME, name) }
        }
        internal const val USB_ONLY = "usb_only"
        internal const val BLUETOOTH_LINK = "bluetooth_link"
        private const val WALKTHROUGH_COMPLETED = "walkthrough_completed"
        private const val WALKTHROUGH_STEP = "walkthrough_step"
        private const val WHATS_NEW_GUIDE_DISMISSED = "whats_new_guide_dismissed"

        /** What [forgetOldPhone] doesn't take along to another phone. */
        private val OF_ONE_PHONE = listOf(
            WALKTHROUGH_COMPLETED, WALKTHROUGH_STEP, OWN_NAME, SELECTED_HOME_DEVICE_ID, APP_QUIT, ANDROID_STOPPED, ANDROID_STOP_AT,
        )

        /**
         * The look of an app nobody chose one for: Bloom, as on the PC. The app started with
         * Graphite up to 0.1.7, so whoever used it then and never picked a look keeps that one.
         */
        internal fun firstTheme(usedBefore: Boolean): String = if (usedBefore) "graphite" else Appearance().theme

        internal fun wasUpdated(context: Context): Boolean = runCatching {
            val info = context.packageManager.getPackageInfo(context.packageName, 0)
            info.lastUpdateTime > info.firstInstallTime
        }.getOrDefault(false)

        val VALID_THEMES = setOf("hive", "bloom", "graphite", "glass")
        val VALID_MODES = setOf("system", "light", "dark")

        fun sanitizeAppearance(
            theme: String?,
            mode: String?,
            seed: String?,
            dynamicColor: Boolean = true,
            amoled: Boolean = false,
            combMotion: Boolean = true,
            homeCardSeed: String? = null,
            direction: String? = null,
        ): Appearance {
            val defaults = Appearance()
            val safeTheme = theme?.takeIf { it in VALID_THEMES } ?: defaults.theme
            val safeMode = mode?.takeIf { it in VALID_MODES } ?: defaults.mode
            val safeSeed = seed?.takeIf { it == "artwork" || it in Tokens.bloomSeeds } ?: defaults.seed
            return Appearance(
                theme = safeTheme,
                mode = safeMode,
                seed = safeSeed,
                dynamicColor = dynamicColor,
                amoled = amoled,
                combMotion = combMotion,
                homeCardSeed = homeCardSeed?.takeIf { it in Tokens.bloomSeeds } ?: normalizeHomeCardHex(homeCardSeed),
                direction = direction?.takeIf { it == Appearance.LEFT_TO_RIGHT } ?: defaults.direction,
            )
        }

        fun sanitizeAppearance(appearance: Appearance): Appearance =
            sanitizeAppearance(
                theme = appearance.theme,
                mode = appearance.mode,
                seed = appearance.seed,
                dynamicColor = appearance.dynamicColor,
                amoled = appearance.amoled,
                combMotion = appearance.combMotion,
                homeCardSeed = appearance.homeCardSeed,
                direction = appearance.direction,
            )

        fun isSuggestClipboardActionsEnabled(context: Context): Boolean =
            (context.applicationContext ?: context)
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(SUGGEST_CLIPBOARD_ACTIONS, true)

        /** How much of the PC's sound the phone holds before playing it, in ms (#321). */
        fun pcSoundBufferMs(context: Context): Int =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getInt(PC_SOUND_BUFFER_MS, MIN_SOUND_BUFFER_MS)
                .coerceIn(MIN_SOUND_BUFFER_MS, MAX_SOUND_BUFFER_MS)

        fun isPcMediaNotificationEnabled(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(PC_MEDIA_NOTIFICATION, true)

        fun isVolumeKeysControlPcEnabled(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(VOLUME_KEYS_CONTROL_PC, true)

        /** Whether phone media pauses when the phone's sound stops playing on a PC (#1445). */
        fun isPauseMediaOnPcSoundStopEnabled(context: Context): Boolean =
            (context.applicationContext ?: context)
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(PAUSE_MEDIA_ON_PC_SOUND_STOP, true)

        /**
         * Whether the phone silences its own notification sounds and vibration
         * while a paired PC that shows them is in use. Off by default: the
         * phone sounds as it always does (#384, #407).
         */
        fun isQuietWhileUsingPc(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(QUIET_WHILE_USING_PC, false)

        /**
         * Keeps NectarLink's tasks out of the recent apps screen, or puts them
         * back (#409): where clearing recent apps also stops what's running,
         * NectarLink then can't be closed by accident.
         */
        fun applyHideFromRecents(context: Context, hide: Boolean) {
            runCatching {
                context.getSystemService(android.app.ActivityManager::class.java)?.appTasks?.forEach {
                    it.setExcludeFromRecents(hide)
                }
            }
        }

        /** Whether NectarLink keeps out of the recent apps screen (#409). */
        fun isHideFromRecents(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(HIDE_FROM_RECENTS, false)

        /** What this phone deletes from itself each time NectarLink starts (#1810): nothing by default. */
        fun startEmpty(context: Context): Set<StartEmptyKind> = StartEmptyKind.read(
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getString(START_EMPTY, null),
        )

        fun setStartEmpty(context: Context, kinds: Set<StartEmptyKind>) {
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .edit { putString(START_EMPTY, StartEmptyKind.write(kinds)) }
        }

        fun isAwayModeEnabled(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(AWAY_MODE, false)

        /** Whether PCs may reach this phone over Bluetooth when nothing else does (#313). */
        fun isBluetoothLinkEnabled(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(BLUETOOTH_LINK, false)

        fun setBluetoothLinkEnabled(context: Context, enabled: Boolean) {
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .edit { putBoolean(BLUETOOTH_LINK, enabled) }
        }

        fun setAwayModeEnabled(context: Context, enabled: Boolean) {
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .edit { putBoolean(AWAY_MODE, enabled) }
        }

        fun isUsbOnlyEnabled(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(USB_ONLY, false)

        fun setUsbOnlyEnabled(context: Context, enabled: Boolean) {
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .edit { putBoolean(USB_ONLY, enabled) }
        }

        fun isBackgroundServiceEnabled(context: Context): Boolean =
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(BACKGROUND_SERVICE_ENABLED, true)

        fun canReconnectInBackground(context: Context): Boolean =
            canReconnectInBackground(isBackgroundServiceEnabled(context), isAppQuit(context), isUsbOnlyEnabled(context))

        internal fun canReconnectInBackground(background: Boolean, quit: Boolean, usbOnly: Boolean): Boolean =
            background && !quit && !usbOnly

        fun isAppQuit(context: Context): Boolean =
            context.getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .getBoolean(APP_QUIT, false)

        fun setAppQuit(context: Context, quit: Boolean) {
            context.getSharedPreferences("appearance", Context.MODE_PRIVATE).edit {
                putBoolean(APP_QUIT, quit)
                remove(ANDROID_STOPPED)
            }
        }

        /**
         * Android's Stop button ended NectarLink at [at] (`ApplicationExitInfo`'s time): it's quit
         * from now on. Only once for each use, and Quit in the app stays that.
         */
        fun noteAndroidStop(context: Context, at: Long) {
            val prefs = context.getSharedPreferences("appearance", Context.MODE_PRIVATE)
            if (prefs.getLong(ANDROID_STOP_AT, 0) == at) return
            val quit = prefs.getBoolean(APP_QUIT, false)
            prefs.edit {
                putLong(ANDROID_STOP_AT, at)
                if (!quit) {
                    putBoolean(APP_QUIT, true)
                    putBoolean(ANDROID_STOPPED, true)
                }
            }
        }

        /** Whether it's quit because of Android's Stop button: a tap on a widget or tile starts it again. */
        fun isStoppedByAndroid(context: Context): Boolean =
            context.getSharedPreferences("appearance", Context.MODE_PRIVATE).let {
                it.getBoolean(APP_QUIT, false) && it.getBoolean(ANDROID_STOPPED, false)
            }

        /**
         * Calls [changed] on the main thread whenever Quit is chosen or undone, until the
         * returned listener is passed to [stopWatchingAppQuit]. Keep the listener: Android
         * holds it weakly.
         */
        fun watchAppQuit(context: Context, changed: () -> Unit): SharedPreferences.OnSharedPreferenceChangeListener {
            val listener = SharedPreferences.OnSharedPreferenceChangeListener { _, key -> if (key == APP_QUIT) changed() }
            context.getSharedPreferences("appearance", Context.MODE_PRIVATE).registerOnSharedPreferenceChangeListener(listener)
            return listener
        }

        fun stopWatchingAppQuit(context: Context, listener: SharedPreferences.OnSharedPreferenceChangeListener) {
            context.getSharedPreferences("appearance", Context.MODE_PRIVATE).unregisterOnSharedPreferenceChangeListener(listener)
        }

        fun setBackgroundServiceEnabled(context: Context, enabled: Boolean) {
            context.applicationContext
                .getSharedPreferences("appearance", Context.MODE_PRIVATE)
                .edit { putBoolean(BACKGROUND_SERVICE_ENABLED, enabled) }
        }
    }
}

