// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.content.Context
import android.hardware.display.DisplayManager
import android.os.Build
import android.view.Display
import androidx.annotation.StringRes
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.ClipboardSaver
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.ReconnectPolicy
import app.nectarlink.android.diag.Reports
import app.nectarlink.android.elevated.WheelAsFinger
import app.nectarlink.android.files.TransferNotifications
import app.nectarlink.android.links.LinkNotifications
import app.nectarlink.android.mic.MicService
import app.nectarlink.android.mirror.SoftKeyboardHider
import app.nectarlink.android.mirror.SoftKeyboardState
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.notifications.PcBatteryAlerts
import app.nectarlink.android.service.ConnectionService
import app.nectarlink.android.ui.AppLanguage
import app.nectarlink.android.ui.DEFAULT_SCREEN_FRAME_RATE
import app.nectarlink.android.ui.DEFAULT_SCREEN_RESOLUTION
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.SCREEN_FRAME_RATES
import app.nectarlink.android.ui.SCREEN_RESOLUTIONS
import app.nectarlink.android.ui.ScreenFrameRates
import app.nectarlink.android.ui.desk.DeskStyle
import app.nectarlink.android.ui.home.HomeDeviceKind
import app.nectarlink.android.ui.home.HomeLayoutRules
import app.nectarlink.android.ui.home.HomeLayoutStore
import app.nectarlink.android.ui.remote.GamepadOptions
import app.nectarlink.android.ui.remote.GamepadPrefs
import app.nectarlink.android.ui.remote.PadArrangement
import app.nectarlink.android.ui.remote.PcPenPrefs
import app.nectarlink.android.ui.remote.PcViewerSound
import app.nectarlink.android.ui.remote.hasStylus
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PagesFile
import app.nectarlink.android.ui.remote.pages.PagesJson
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.ui.settings.CLIPBOARD_RECEIVE_TOGGLE
import app.nectarlink.android.ui.settings.DeviceAccess
import app.nectarlink.android.ui.settings.SettingRow
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.android.ui.theme.normalizeHomeCardHex
import app.nectarlink.android.wifi.WIFI_SHARE_TOGGLE
import org.json.JSONObject

/** Where a copied setting is kept on the phone. */
internal sealed interface Place {
    /** A value in one of the app's preferences files. */
    data class Saved(
        val file: String,
        val name: String,
        /** The switch in the same [file] this one goes by until it's set itself. */
        val follows: String? = null,
    ) : Place

    /** The Home layout devices of [kind] start with. */
    data class Home(val kind: HomeDeviceKind) : Place

    /** The pages of Control PC. */
    data object ControlPages : Place

    /** The app's language, which Android keeps. */
    data object Language : Place

    /** Copy screenshots: saved as the time it was turned on. */
    data object Screenshots : Place

    /** The daily count, which a Google Play install has off until it's answered. */
    data object DailyCount : Place

    /** Kept by the core, so it can change only while the core runs. */
    enum class InCore : Place { CLIPBOARD_HISTORY, TIMELINE_DAYS, LOCALSEND }
}

/** What this phone and build can do, for the settings that need it. */
internal data class ThisPhone(
    val ownLanguage: Boolean,
    val wallpaperColors: Boolean,
    val fastestScreen: Int,
    val stylus: Boolean,
    val updatesItself: Boolean,
    /** What a PC types arrives while the phone's keyboard is hidden (`SoftKeyboardState.onByDefault`). */
    val typesWithKeyboardHidden: Boolean = true,
) {
    companion object {
        fun of(context: Context): ThisPhone {
            val display = context.getSystemService(DisplayManager::class.java)?.getDisplay(Display.DEFAULT_DISPLAY)
            val now = display?.mode
            val rates = display?.supportedModes.orEmpty()
                .filter { now != null && it.physicalWidth == now.physicalWidth && it.physicalHeight == now.physicalHeight }
                .map { it.refreshRate }
            return ThisPhone(
                ownLanguage = AppLanguage.supported,
                wallpaperColors = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S,
                fastestScreen = ScreenFrameRates(rates).choices.last(),
                stylus = hasStylus() || PcPenPrefs.wasStylusSeen(context),
                updatesItself = (context.applicationContext as? NectarlinkApplication)?.updater?.enabled == true,
                typesWithKeyboardHidden = SoftKeyboardState.onByDefault(),
            )
        }
    }
}

/**
 * One setting a settings file holds. Its [default]'s type is the only one a file may give
 * it, and [takes] turns a file's value into the one the app keeps, or null for one the app
 * wouldn't. A setting with [never] opens something sensitive at that value: an import
 * leaves it out and names it by its [title], and so it does with one this phone can't do
 * ([works]).
 */
internal class CopiedSetting(
    val key: String,
    val place: Place,
    val default: Any,
    @StringRes val title: Int = 0,
    val never: Any? = null,
    val works: (ThisPhone, Any) -> Boolean = { _, _ -> true },
    /** Puts a new value to work in the running app, on the main thread. */
    val after: (NectarlinkApplication, Any) -> Unit = { _, _ -> },
    private val takes: (Any) -> Any? = { it },
) {
    /** The value [raw] from a file stands for, or null when the app wouldn't take it. */
    fun read(raw: Any?): Any? = when {
        place is Place.Home || place is Place.ControlPages -> (raw as? JSONObject)?.let { layout -> runCatching { layout.toString() }.getOrNull() }
        default is Boolean -> raw as? Boolean
        default is Int -> raw as? Int
        default is Float -> (raw as? Number)?.toFloat()
        else -> raw as? String
    }?.let { value ->
        // A file can be made by hand: whatever it trips over, it's a value the app wouldn't take.
        try {
            takes(value)
        } catch (_: RuntimeException) {
            null
        } catch (_: StackOverflowError) {
            null
        }
    }

    /** [value] as a file holds it. */
    fun json(value: Any): Any = when {
        place is Place.Home || place is Place.ControlPages -> JSONObject(value as String)
        // As written, not as the nearest double: 1.1, not 1.10000002.
        value is Float -> value.toString().toDouble()
        else -> value
    }
}

/** The settings as they are on this phone; [state] is the running core's. */
internal class SettingsNow(private val context: Context, private val state: CoreState) {
    /** What an import would change. */
    fun value(setting: CopiedSetting): Any = when (val place = setting.place) {
        is Place.Saved -> {
            val prefs = context.getSharedPreferences(place.file, Context.MODE_PRIVATE)
            when (val default = setting.default) {
                is Boolean -> prefs.getBoolean(place.name, place.follows?.let { prefs.getBoolean(it, default) } ?: default)
                is Int -> prefs.getInt(place.name, default)
                is Float -> prefs.getFloat(place.name, default)
                else -> prefs.getString(place.name, null) ?: default
            }
        }
        is Place.Home -> HomeLayoutRules.toJson(HomeLayoutStore.startingLayout(context, place.kind))
        // As they'd come from a file, so one from this phone changes nothing here.
        Place.ControlPages -> PagesJson.write(PagesFile.into(PagesStore(context).load(pcs())))
        Place.Language -> if (AppLanguage.supported) AppLanguage.current(context) else ""
        Place.Screenshots -> PhoneClipboard.screenshotSyncSince(context) != Long.MAX_VALUE
        Place.DailyCount -> Reports.dailyCountOn(context)
        Place.InCore.CLIPBOARD_HISTORY -> state.clipboardHistoryEnabled
        Place.InCore.TIMELINE_DAYS -> state.timelineRetentionDays.toInt()
        Place.InCore.LOCALSEND -> state.localsendEnabled
    }

    private fun pcs(): Set<String> = state.devices.filter { !it.isAndroid }.map { it.id }.toSet()

    /**
     * Off only because of who made this [phone] (`SoftKeyboardState.onByDefault`), and never
     * touched: that's nothing to turn off on another one.
     */
    fun offForItsMaker(setting: CopiedSetting, phone: ThisPhone): Boolean {
        val place = setting.place as? Place.Saved ?: return false
        return !phone.typesWithKeyboardHidden && place.file == SoftKeyboardHider.PREFS && place.name == SoftKeyboardHider.ENABLED &&
            !context.getSharedPreferences(place.file, Context.MODE_PRIVATE).contains(place.name)
    }

    /**
     * What goes in a file. What's chosen for each PC goes in only where all of them have
     * the same, as what a PC starts with on the other phone.
     */
    fun copied(setting: CopiedSetting): Any {
        val place = setting.place
        val pcs = state.devices.filter { !it.isAndroid }
        return when {
            place is Place.Home -> {
                val ids = state.devices.filter { it.isAndroid == (place.kind == HomeDeviceKind.PEER) }.map { it.id }
                HomeLayoutRules.toJson(HomeLayoutStore.sharedLayout(context, place.kind, ids))
            }
            place is Place.ControlPages -> PagesJson.write(PagesFile.out(PagesStore(context).load(pcs())))
            place is Place.Saved && place.file == NewPcSwitches.PREFS && pcs.isNotEmpty() -> {
                val open = setting.never as Boolean
                if (pcs.all { NewPcSwitches.isTight(context, it, place.name) }) !open else open
            }
            else -> value(setting)
        }
    }
}

private const val LOOK = "appearance"
private const val VIEWER = PcViewerSound.PREFS

/** The GitHub build's update choices, as its AppUpdater keeps them. */
private const val UPDATES = "updates"

/**
 * Every setting a settings file holds (#1709). What isn't here never leaves the phone:
 * its identity and keys, paired devices, tokens, permissions, folders and files, histories,
 * and everything for unlocking a PC, Elevated, Assist and what a PC may browse, control,
 * back up or start. A test holds this list against [SettingRow], so a new setting needs a
 * decision.
 */
internal object CopiedSettings {
    /** How long the Timeline can keep things, in days; 0 keeps everything. */
    private val TIMELINE_CHOICES = listOf(30, 90, 365, 0)

    val all: List<CopiedSetting> = buildList {
        look()
        home()
        clipboardAndFiles()
        screenAndSound()
        connectionAndBattery()
        desk()
        newPcs()
        app()
    }

    private val byKey = all.associateBy { it.key }

    fun byKey(key: String): CopiedSetting? = byKey[key]

    private fun oneOf(choices: Collection<Any>): (Any) -> Any? = { value -> value.takeIf { it in choices } }

    private fun MutableList<CopiedSetting>.look() {
        val first = Appearance()
        fun look(key: String, name: String, default: Any, takes: (Any) -> Any? = { it }) =
            add(CopiedSetting(key, Place.Saved(LOOK, name), default, takes = takes))
        look("look.theme", Preferences.THEME, first.theme, oneOf(Preferences.VALID_THEMES))
        look("look.mode", Preferences.MODE, first.mode, oneOf(Preferences.VALID_MODES))
        look("look.color", Preferences.SEED, first.seed, oneOf(Tokens.bloomSeeds.keys + "artwork"))
        look("look.pureBlack", Preferences.AMOLED, first.amoled)
        look("look.combMotion", Preferences.COMB_MOTION, first.combMotion)
        // It counts only in Arabic and Persian, and waits for them in any other language.
        look("look.direction", Preferences.DIRECTION, first.direction, oneOf(listOf("", Appearance.LEFT_TO_RIGHT)))
        // Empty follows the theme.
        look("look.homeCardColor", Preferences.HOME_CARD_SEED, "") { value ->
            val color = value as String
            if (color.isEmpty() || color in Tokens.bloomSeeds) color else normalizeHomeCardHex(color)
        }
        add(
            CopiedSetting(
                "look.wallpaperColors", Place.Saved(LOOK, Preferences.DYNAMIC), first.dynamicColor,
                title = SettingRow.WALLPAPER_COLORS.title,
                works = { phone, _ -> phone.wallpaperColors },
            ),
        )
        // Empty follows the phone.
        add(
            CopiedSetting(
                "look.language", Place.Language, "",
                title = SettingRow.LANGUAGE.title,
                works = { phone, _ -> phone.ownLanguage },
                takes = oneOf(AppLanguage.languages.map { it.first } + ""),
            ),
        )
    }

    private fun MutableList<CopiedSetting>.home() {
        for (kind in HomeDeviceKind.entries) {
            add(
                CopiedSetting(
                    "home.${kind.key}", Place.Home(kind), "",
                    after = { app, _ -> HomeLayoutStore.startingLayoutsChanged(app) },
                    takes = { text ->
                        val read = HomeLayoutRules.fromJson(text as String, kind)
                        if (read.corrupt) null else HomeLayoutRules.toJson(read.layout)
                    },
                ),
            )
        }
    }

    private fun MutableList<CopiedSetting>.clipboardAndFiles() {
        add(
            CopiedSetting(
                "clipboard.suggestions", Place.Saved(LOOK, Preferences.SUGGEST_CLIPBOARD_ACTIONS), true,
                after = { app, on -> if (on == false) LinkNotifications.dismissClipSuggestion(app) },
            ),
        )
        add(CopiedSetting("clipboard.saveImages", Place.Saved(ClipboardSaver.PREFS, ClipboardSaver.AUTO_SAVE_IMAGES), false))
        add(CopiedSetting("clipboard.screenshots", Place.Screenshots, false))
        add(CopiedSetting("clipboard.history", Place.InCore.CLIPBOARD_HISTORY, true))
        add(
            CopiedSetting(
                "clipboard.passwords", Place.Saved(PhoneClipboard.PREFS, PhoneClipboard.SYNC_PASSWORDS), false,
                title = SettingRow.CLIP_PASSWORDS.title, never = true,
            ),
        )
        add(
            CopiedSetting(
                "files.openReceived", Place.Saved(TransferNotifications.PREFS, TransferNotifications.OPEN_SHARED_FILES), false,
                title = SettingRow.OPEN_SHARED.title, never = true,
            ),
        )
        add(
            CopiedSetting(
                "files.localSend", Place.InCore.LOCALSEND, false,
                title = SettingRow.LOCALSEND.title, never = true,
            ),
        )
    }

    private fun MutableList<CopiedSetting>.screenAndSound() {
        add(CopiedSetting("screen.resolution", Place.Saved(LOOK, Preferences.SCREEN_RESOLUTION), DEFAULT_SCREEN_RESOLUTION, takes = oneOf(SCREEN_RESOLUTIONS)))
        add(
            CopiedSetting(
                "screen.frameRate", Place.Saved(LOOK, Preferences.SCREEN_FRAME_RATE), DEFAULT_SCREEN_FRAME_RATE,
                title = SettingRow.FRAME_RATE.title,
                works = { phone, rate -> (rate as Int) <= phone.fastestScreen },
                takes = oneOf(SCREEN_FRAME_RATES),
            ),
        )
        add(
            CopiedSetting(
                "screen.touchpadSpeed", Place.Saved(LOOK, Preferences.TOUCHPAD_SENSITIVITY), 1.0f,
                takes = { speed -> speed.takeIf { (it as Float) in 0.4f..3.0f } },
            ),
        )
        add(
            CopiedSetting(
                "screen.hideKeyboard", Place.Saved(SoftKeyboardHider.PREFS, SoftKeyboardHider.ENABLED),
                SoftKeyboardState.onByDefault(),
                title = SettingRow.HIDE_KEYBOARD.title,
                works = { phone, on -> on == false || phone.typesWithKeyboardHidden },
                after = { app, on -> SoftKeyboardHider.setEnabled(app, on as Boolean) },
            ),
        )
        add(
            CopiedSetting(
                "screen.wheelAsFinger", Place.Saved(WheelAsFinger.PREFS, WheelAsFinger.ENABLED), false,
                after = { app, on -> WheelAsFinger.set(app, on as Boolean) },
            ),
        )
        add(
            CopiedSetting(
                "screen.gamepadHidesControls", Place.Saved(GamepadPrefs.PREFS, GamepadPrefs.AUTO_HIDE_CONTROLS), false,
                after = { app, on -> GamepadPrefs.setAutoHideControls(app, on as Boolean) },
            ),
        )
        fun gamepad(key: String, name: String, default: Any, follows: String? = null, takes: (Any) -> Any? = { it }) = add(
            CopiedSetting(
                key, Place.Saved(GamepadPrefs.PREFS, name, follows), default,
                after = { app, _ -> GamepadPrefs.reloadOptions(app) },
                takes = takes,
            ),
        )
        gamepad("screen.gamepadSize", GamepadPrefs.SIZE, 100, takes = oneOf(GamepadOptions.SIZES))
        gamepad("screen.gamepadVibration", GamepadPrefs.VIBRATION, true)
        gamepad("screen.gamepadTriggersPartway", GamepadPrefs.PARTWAY, false)
        gamepad("screen.gamepadRumble", GamepadPrefs.RUMBLE, true, follows = GamepadPrefs.VIBRATION)
        gamepad("screen.gamepadVisibility", GamepadPrefs.VISIBILITY, 66, takes = oneOf(GamepadOptions.VISIBILITIES))
        // As the app writes it: what it doesn't know in a file stays out.
        val arranged = { text: Any -> PadArrangement.read(text as String)?.write() }
        gamepad("screen.gamepadArrangement", GamepadPrefs.ARRANGEMENT, "", takes = arranged)
        gamepad("screen.gamepadArrangementOverPicture", GamepadPrefs.ARRANGEMENT_OVER_PICTURE, "", takes = arranged)
        add(
            CopiedSetting(
                "screen.controlPages", Place.ControlPages, PagesJson.write(PageKinds.standard()),
                takes = { text -> PagesJson.read(text as String)?.let { PagesJson.write(PagesFile.into(it)) } },
            ),
        )
        add(CopiedSetting("screen.pcSoundOnPhone", Place.Saved(VIEWER, PcViewerSound.KEY), false))
        fun stylus(key: String, name: String, default: Any, row: SettingRow, takes: (Any) -> Any? = { it }) = add(
            CopiedSetting(
                key, Place.Saved(VIEWER, name), default,
                title = row.title,
                works = { phone, _ -> phone.stylus },
                after = { app, _ -> PcPenPrefs.reload(app) },
                takes = takes,
            ),
        )
        stylus("stylus.asPen", PcPenPrefs.USE_AS_PEN, true, SettingRow.STYLUS_PEN)
        stylus(
            "stylus.sideButton", PcPenPrefs.SIDE_BUTTON, PcPenPrefs.BUTTON_PEN, SettingRow.STYLUS_BUTTON,
            oneOf(listOf(PcPenPrefs.BUTTON_PEN, PcPenPrefs.BUTTON_ERASER)),
        )
        stylus(
            "stylus.pressure", PcPenPrefs.PRESSURE_FEEL, PcPenPrefs.FEEL_NORMAL, SettingRow.STYLUS_PRESSURE,
            oneOf(listOf(PcPenPrefs.FEEL_SOFT, PcPenPrefs.FEEL_NORMAL, PcPenPrefs.FEEL_FIRM)),
        )

        add(
            CopiedSetting(
                "sound.pcMedia", Place.Saved(LOOK, Preferences.PC_MEDIA_NOTIFICATION), true,
                after = { app, on -> app.core.pcMedia.showNotification(on as Boolean) },
            ),
        )
        add(
            CopiedSetting(
                "sound.volumeButtons", Place.Saved(LOOK, Preferences.VOLUME_KEYS_CONTROL_PC), true,
                after = { app, on -> app.core.pcMedia.volumeKeys(on as Boolean) },
            ),
        )
        add(CopiedSetting("sound.pauseWhenItStops", Place.Saved(LOOK, Preferences.PAUSE_MEDIA_ON_PC_SOUND_STOP), true))
        add(
            CopiedSetting(
                "sound.bufferMs", Place.Saved(LOOK, Preferences.PC_SOUND_BUFFER_MS), Preferences.MIN_SOUND_BUFFER_MS,
                after = { app, ms -> app.core.setPcSoundBufferMs(ms as Int) },
                takes = { ms -> ms.takeIf { (it as Int) in Preferences.MIN_SOUND_BUFFER_MS..Preferences.MAX_SOUND_BUFFER_MS } },
            ),
        )
        add(
            CopiedSetting(
                "notifications.quietWhileUsingPc", Place.Saved(LOOK, Preferences.QUIET_WHILE_USING_PC), false,
                after = { app, _ ->
                    NotificationListener.refreshHostHints()
                    app.core.refreshCapabilities()
                },
            ),
        )
    }

    private fun MutableList<CopiedSetting>.connectionAndBattery() {
        add(
            CopiedSetting(
                "connection.mobileData", Place.Saved(LOOK, Preferences.AWAY_MODE), false,
                after = { app, on -> app.core.setAwayMode(on as Boolean) },
            ),
        )
        add(
            CopiedSetting(
                "connection.bluetooth", Place.Saved(LOOK, Preferences.BLUETOOTH_LINK), false,
                after = { app, on -> app.core.setBluetoothLink(on as Boolean) },
            ),
        )
        add(
            CopiedSetting(
                "connection.knownNetworksOnly", Place.Saved(ReconnectPolicy.PREFS, ReconnectPolicy.KNOWN_ONLY), false,
                after = { app, on -> app.core.setReconnectKnownOnly(on as Boolean) },
            ),
        )
        add(
            CopiedSetting(
                "connection.stopLookingMinutes", Place.Saved(ReconnectPolicy.PREFS, ReconnectPolicy.GIVE_UP_MINUTES), 0,
                after = { app, minutes -> app.core.setReconnectGiveUpMinutes(minutes as Int) },
                takes = oneOf(ReconnectPolicy.GIVE_UP_CHOICES),
            ),
        )
        add(
            CopiedSetting(
                "battery.runInBackground", Place.Saved(LOOK, Preferences.BACKGROUND_SERVICE_ENABLED), true,
                after = { app, on ->
                    if (on == true) {
                        app.core.start()
                        ConnectionService.start(app, fromForeground = true)
                    } else {
                        ConnectionService.stop(app)
                    }
                },
            ),
        )
        add(
            CopiedSetting(
                "battery.hideFromRecents", Place.Saved(LOOK, Preferences.HIDE_FROM_RECENTS), false,
                after = { app, on -> Preferences.applyHideFromRecents(app, on as Boolean) },
            ),
        )
        add(
            CopiedSetting(
                "battery.otherDevicesAlerts", Place.Saved(PcBatteryAlerts.PREFS, PcBatteryAlerts.ON), true,
                after = { app, on -> PcBatteryAlerts.setEnabled(app, on as Boolean) },
            ),
        )
        val first = BatteryLimits()
        fun limit(key: String, name: String, default: Any, takes: (Any) -> Any? = { it }) = add(
            CopiedSetting(
                key, Place.Saved(BatteryLimits.PREFS, name), default,
                after = { app, _ -> BatteryLimits.reload(app) },
                takes = takes,
            ),
        )
        limit("battery.limits", BatteryLimits.ENABLED, first.enabled)
        limit("battery.unplugAlert", BatteryLimits.UPPER_ON, first.upperOn)
        limit("battery.unplugAt", BatteryLimits.UPPER, first.upper, oneOf(BatteryLimits.UPPER_CHOICES))
        limit("battery.plugInAlert", BatteryLimits.LOWER_ON, first.lowerOn)
        limit("battery.plugInAt", BatteryLimits.LOWER, first.lower, oneOf(BatteryLimits.LOWER_CHOICES))
        limit("battery.silentAtNight", BatteryLimits.SILENT_AT_NIGHT, first.silentAtNight)
        limit("battery.alertPcs", BatteryLimits.ALERT_PC, first.alertPc)
    }

    /** Desk clock reads its look each time it opens. */
    private fun MutableList<CopiedSetting>.desk() {
        val first = DeskStyle()
        fun desk(key: String, name: String, default: Any, takes: (Any) -> Any? = { it }) =
            add(CopiedSetting("desk.$key", Place.Saved(DeskStyle.PREFS, name), default, takes = takes))
        desk("background", DeskStyle.BACKGROUND, first.background.name, oneOf(DeskStyle.Background.entries.map { it.name }))
        desk("font", DeskStyle.FONT, first.font.name, oneOf(DeskStyle.Font.entries.map { it.name }))
        desk("layout", DeskStyle.LAYOUT, first.layout.name, oneOf(DeskStyle.Layout.entries.map { it.name }))
        desk("seconds", DeskStyle.SECONDS, first.seconds)
        desk("date", DeskStyle.DATE, first.date)
        desk("media", DeskStyle.MEDIA, first.media)
        desk("battery", DeskStyle.BATTERY, first.battery)
        desk("nightInTheDark", DeskStyle.AUTO_NIGHT, first.autoNight)
        desk("backToClock", DeskStyle.AUTO_RETURN, first.autoReturn.name, oneOf(DeskStyle.AutoReturn.entries.map { it.name }))
        desk("tasks", DeskStyle.TASKS, first.tasks)
        desk("tasksAtNight", DeskStyle.TASKS_AT_NIGHT, first.tasksAtNight.name, oneOf(DeskStyle.TasksAtNight.entries.map { it.name }))
        desk("clearTasksDaily", DeskStyle.CLEAR_TASKS_DAILY, first.clearTasksDaily)
    }

    /** What a PC paired from now on starts with ([NewPcSwitches]): a file only ever turns these off. */
    private fun MutableList<CopiedSetting>.newPcs() {
        fun switch(name: String, row: SettingRow) =
            add(CopiedSetting("newPc.$name", Place.Saved(NewPcSwitches.PREFS, name), true, title = row.title, never = true))
        DeviceAccess.entries.forEach { switch(it.toggle, it.row) }
        switch(MicService.TOGGLE_NAME, SettingRow.DEV_MIC)
        switch(NewPcSwitches.LINKS, SettingRow.DEV_LINKS)
        switch(CLIPBOARD_RECEIVE_TOGGLE, SettingRow.DEV_CLIP_ACCEPT)
        switch(WIFI_SHARE_TOGGLE, SettingRow.DEV_WIFI)
        switch(NewPcSwitches.SHARE_CLIPBOARD, SettingRow.DEV_CLIP_SHARE)
        // On is the careful side of this one: the phone asks each time.
        add(
            CopiedSetting(
                "newPc.${NewPcSwitches.ASK_FOR_SCREEN}", Place.Saved(NewPcSwitches.PREFS, NewPcSwitches.ASK_FOR_SCREEN), false,
                title = SettingRow.DEV_MIRROR_ASK.title, never = false,
            ),
        )
    }

    private fun MutableList<CopiedSetting>.app() {
        add(CopiedSetting("privacy.timelineDays", Place.InCore.TIMELINE_DAYS, 90, takes = oneOf(TIMELINE_CHOICES)))
        add(
            CopiedSetting(
                "privacy.dailyCount", Place.DailyCount, false,
                title = SettingRow.DAILY_COUNT.title, never = true,
                after = { app, _ -> Reports.setDailyCount(app, false) },
            ),
        )
        fun update(key: String, name: String, default: Any, row: SettingRow, takes: (Any) -> Any? = { it }) = add(
            CopiedSetting(
                key, Place.Saved(UPDATES, name), default,
                title = row.title,
                works = { phone, _ -> phone.updatesItself },
                after = { app, _ -> app.updater.settingsImported() },
                takes = takes,
            ),
        )
        update("updates.check", "autoCheck", true, SettingRow.UPDATE_AUTO_CHECK)
        update("updates.install", "autoInstall", true, SettingRow.UPDATE_AUTO_INSTALL)
        update("updates.channel", "channel", "stable", SettingRow.UPDATE_CHANNEL, oneOf(listOf("stable", "nightly")))
    }

    /** Whether going from [now] to [then] days deletes some of the Timeline. */
    fun timelineShrinks(now: Int, then: Int): Boolean = then != 0 && (now == 0 || then < now)
}
