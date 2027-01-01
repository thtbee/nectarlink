// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.app.Application
import android.content.Context
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.home.HomeDeviceKind
import app.nectarlink.android.ui.home.HomeLayoutRules
import app.nectarlink.android.ui.remote.GamepadPrefs
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.ButtonRow
import app.nectarlink.android.ui.remote.pages.PageButton
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PagesJson
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.ui.settings.SettingRow
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowBuild

/** What goes in the phone's settings file, and what reading one changes and leaves out (#1709). */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class SettingsFileTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val able = ThisPhone(ownLanguage = true, wallpaperColors = true, fastestScreen = 90, stylus = true, updatesItself = true)
    private val defaults: (CopiedSetting) -> Any = { setting ->
        val place = setting.place
        if (place is Place.Home) HomeLayoutRules.toJson(HomeLayoutRules.defaultLayout(place.kind)) else setting.default
    }

    private fun setting(key: String) = checkNotNull(CopiedSettings.byKey(key)) { key }

    private fun file(vararg settings: Pair<String, Any?>) = JSONObject()
        .put("format", 1).put("app", "NectarLink").put("device", "phone")
        .put("settings", JSONObject().apply { settings.forEach { (key, value) -> put(key, value) } })

    private fun read(file: JSONObject, phone: ThisPhone = able, now: (CopiedSetting) -> Any = defaults) =
        SettingsFile.parse(file.toString(), phone, now)

    private fun found(file: JSONObject, phone: ThisPhone = able, now: (CopiedSetting) -> Any = defaults) =
        read(file, phone, now) as SettingsFound.Settings

    private fun changes(vararg settings: Pair<String, Any?>) = found(file(*settings)).changes.mapKeys { it.key.key }

    private fun pc(id: String, accessOff: Set<String> = emptySet(), mic: Boolean = true) = Device(
        id = id, name = "PC $id", kind = DeviceKind.DESKTOP, model = null, pairedAt = 1, link = Link.Offline(null),
        micEnabled = mic, accessOff = accessOff,
    )

    @Test
    fun `every setting has one name and one place, and says what it's called when it can be left out`() {
        assertEquals(CopiedSettings.all.size, CopiedSettings.all.map { it.key }.toSet().size)
        assertEquals(CopiedSettings.all.size, CopiedSettings.all.map { it.place }.toSet().size)
        val nothing = ThisPhone(ownLanguage = false, wallpaperColors = false, fastestScreen = 0, stylus = false, updatesItself = false)
        for (setting in CopiedSettings.all) {
            val value = defaults(setting)
            assertNotNull("${setting.key} takes its own default", setting.read(setting.json(value)))
            if (setting.never != null || !setting.works(nothing, value)) assertTrue(setting.key, setting.title != 0)
        }
    }

    /** What an import may never turn on: each of these only ever goes the careful way. */
    @Test
    fun `what opens something sensitive is never turned on`() {
        val sensitive = listOf("clipboard.passwords", "files.openReceived", "files.localSend", "privacy.dailyCount")
        for (key in sensitive) {
            val on = found(file(key to true))
            assertTrue(key, on.changes.isEmpty())
            assertEquals(key, listOf(setting(key)), on.byHand)
            // Turning it off is fine.
            val off = found(file(key to false)) { if (it.key == key) true else defaults(it) }
            assertEquals(key, mapOf(setting(key) to false), off.changes)
        }
        // What a new PC may do is only ever narrowed.
        val newPc = CopiedSettings.all.filter { it.key.startsWith("newPc.") }
        assertEquals(15, newPc.size)
        for (setting in newPc) {
            val open = setting.never as Boolean
            assertEquals("the app's own start is the open side", open, setting.default)
            val widened = found(file(setting.key to open)) { if (it == setting) !open else defaults(it) }
            assertTrue(setting.key, widened.changes.isEmpty())
            assertEquals(listOf(setting), widened.byHand)
            assertEquals(mapOf(setting to !open), found(file(setting.key to !open)).changes)
        }
        assertEquals(sensitive.toSet() + newPc.map { it.key }, CopiedSettings.all.filter { it.never != null }.map { it.key }.toSet())
    }

    /**
     * Every row of Settings is either in the file or left out for a reason, so a new setting
     * needs a decision before this passes.
     */
    @Test
    fun `every row of Settings is in the file or left out for a reason`() {
        val copied = mapOf(
            SettingRow.QUIET to "notifications.quietWhileUsingPc",
            SettingRow.CLIP_PASSWORDS to "clipboard.passwords",
            SettingRow.CLIP_SCREENSHOTS to "clipboard.screenshots",
            SettingRow.CLIP_SAVE_IMAGES to "clipboard.saveImages",
            SettingRow.CLIP_SUGGEST to "clipboard.suggestions",
            SettingRow.CLIPBOARD_HISTORY to "clipboard.history",
            SettingRow.OPEN_SHARED to "files.openReceived",
            SettingRow.LOCALSEND to "files.localSend",
            SettingRow.RESOLUTION to "screen.resolution",
            SettingRow.FRAME_RATE to "screen.frameRate",
            SettingRow.TOUCHPAD to "screen.touchpadSpeed",
            SettingRow.GAMEPAD_AUTO_HIDE to "screen.gamepadHidesControls",
            SettingRow.HIDE_KEYBOARD to "screen.hideKeyboard",
            SettingRow.WHEEL_FINGER to "screen.wheelAsFinger",
            SettingRow.STYLUS_PEN to "stylus.asPen",
            SettingRow.STYLUS_BUTTON to "stylus.sideButton",
            SettingRow.STYLUS_PRESSURE to "stylus.pressure",
            SettingRow.PC_MEDIA to "sound.pcMedia",
            SettingRow.VOLUME_KEYS to "sound.volumeButtons",
            SettingRow.PAUSE_ON_PC_SOUND_STOP to "sound.pauseWhenItStops",
            SettingRow.SOUND_BUFFER to "sound.bufferMs",
            SettingRow.MOBILE_DATA to "connection.mobileData",
            SettingRow.BLUETOOTH to "connection.bluetooth",
            SettingRow.KNOWN_NETWORKS to "connection.knownNetworksOnly",
            SettingRow.GIVE_UP to "connection.stopLookingMinutes",
            SettingRow.RUN_IN_BACKGROUND to "battery.runInBackground",
            SettingRow.HIDE_RECENTS to "battery.hideFromRecents",
            SettingRow.DEVICE_BATTERY to "battery.otherDevicesAlerts",
            SettingRow.BATTERY_LIMITS to "battery.limits",
            SettingRow.LIMIT_UPPER to "battery.unplugAt",
            SettingRow.LIMIT_LOWER to "battery.plugInAt",
            SettingRow.LIMIT_SILENT to "battery.silentAtNight",
            SettingRow.LIMIT_PC to "battery.alertPcs",
            SettingRow.LANGUAGE to "look.language",
            SettingRow.DIRECTION to "look.direction",
            SettingRow.THEME to "look.theme",
            SettingRow.MODE to "look.mode",
            SettingRow.WALLPAPER_COLORS to "look.wallpaperColors",
            SettingRow.SWATCHES to "look.color",
            SettingRow.ARTWORK_COLOR to "look.color",
            SettingRow.AMOLED to "look.pureBlack",
            SettingRow.COMB to "look.combMotion",
            SettingRow.HOME_CARD_COLOR to "look.homeCardColor",
            SettingRow.NOW_PLAYING to "home.pc",
            SettingRow.TIMELINE to "privacy.timelineDays",
            SettingRow.DAILY_COUNT to "privacy.dailyCount",
            SettingRow.UPDATE_AUTO_CHECK to "updates.check",
            SettingRow.UPDATE_AUTO_INSTALL to "updates.install",
            SettingRow.UPDATE_CHANNEL to "updates.channel",
            SettingRow.DEV_USE_NOTIFICATIONS to "newPc.notifications",
            SettingRow.DEV_USE_MESSAGES to "newPc.messages",
            SettingRow.DEV_USE_CALLS to "newPc.calls",
            SettingRow.DEV_USE_CONTACTS to "newPc.contacts",
            SettingRow.DEV_USE_PHOTOS to "newPc.photos",
            SettingRow.DEV_USE_SCREEN to "newPc.mirroring",
            SettingRow.DEV_USE_CAMERA to "newPc.webcam",
            SettingRow.DEV_USE_QUICK_SETTINGS to "newPc.toggles",
            SettingRow.DEV_USE_MEDIA to "newPc.media",
            SettingRow.DEV_MIC to "newPc.mic",
            SettingRow.DEV_LINKS to "newPc.links",
            SettingRow.DEV_CLIP_ACCEPT to "newPc.clipboard_receive",
            SettingRow.DEV_WIFI to "newPc.wifi_share",
            SettingRow.DEV_CLIP_SHARE to "newPc.clipboard_share",
            SettingRow.DEV_MIRROR_ASK to "newPc.ask_for_screen",
        )
        val leftOut = listOf(
            "who this phone is and what it's paired with" to listOf(SettingRow.OWN_NAME, SettingRow.PAIR, SettingRow.DEV_UNPAIR, SettingRow.COMPANION),
            "a permission Android gives" to listOf(
                SettingRow.PERM_OVERLAY, SettingRow.PERM_APPS, SettingRow.PERM_NOTIFICATIONS, SettingRow.PERM_CALLS, SettingRow.PERM_CONTACTS,
                SettingRow.PERM_SMS, SettingRow.PERM_PHOTOS, SettingRow.PERM_ALL_FILES, SettingRow.PERM_DND, SettingRow.PERM_BRIGHTNESS,
                SettingRow.PERM_BACKGROUND,
            ),
            "Elevated and Assist: set up on each phone, and they control it" to listOf(
                SettingRow.POWER_LEVEL, SettingRow.POWER_ASSIST, SettingRow.POWER_ELEVATED, SettingRow.KEEP_LISTED, SettingRow.ON_DEMAND,
                SettingRow.AUTO_WIRELESS, SettingRow.STAY_WITHOUT_WIFI, SettingRow.WATCHDOG, SettingRow.CLIP_BACKGROUND, SettingRow.CLIP_STARTUP,
            ),
            "the apps on that phone" to listOf(SettingRow.BANKING, SettingRow.BANKING_CHOOSE, SettingRow.BANKING_SERVICES, SettingRow.RECEIVED_FOLDER),
            "files and folders of that phone" to listOf(SettingRow.FOLDERS, SettingRow.SAVE_FOLDER, SettingRow.RING_SOUND),
            "how that phone reaches its PCs now" to listOf(SettingRow.USB_ONLY, SettingRow.RELAY, SettingRow.RELAY_CHECK, SettingRow.RELAY_ADD, SettingRow.DEV_BLUETOOTH_ONLY),
            "lets a PC or phone in, so it's turned on by hand for each" to listOf(
                SettingRow.DEV_STORAGE, SettingRow.DEV_CONTROL, SettingRow.DEV_SCREEN_ASKS, SettingRow.DEV_MANAGE_APPS, SettingRow.DEV_AUTO_START,
                SettingRow.DEV_BACKUP, SettingRow.DEV_BACKUP_CONTACTS, SettingRow.DEV_UNLOCK,
            ),
            "measured for one PC, with its beacon" to listOf(
                SettingRow.DEV_AWAY, SettingRow.AWAY_NOTIFY, SettingRow.AWAY_CONTROL, SettingRow.AWAY_CLIPBOARD, SettingRow.AWAY_LEVEL, SettingRow.AWAY_MEASURE,
            ),
            "histories, caches and tasks" to listOf(
                SettingRow.NOTIFICATION_HISTORY, SettingRow.DESK_TASKS, SettingRow.MESSAGE_CACHE, SettingRow.PHOTO_CACHE,
                SettingRow.RECEIVED_HISTORY, SettingRow.START_EMPTY, SettingRow.CLEAR_EVERYTHING,
            ),
            "a button, page or link, not a setting" to listOf(
                SettingRow.STYLUS, SettingRow.RESET_HOME, SettingRow.EXPORT_SETTINGS, SettingRow.IMPORT_SETTINGS, SettingRow.PRIVACY_POLICY,
                SettingRow.REPORT, SettingRow.YOUR_REPORTS, SettingRow.GUIDE, SettingRow.WALKTHROUGH, SettingRow.UPDATE_CHECK,
                SettingRow.LICENSES, SettingRow.DEV_WIFI_SHARE, SettingRow.WIDGETS,
                SettingRow.DISCORD, SettingRow.X, SettingRow.GITHUB, SettingRow.SUPPORT, SettingRow.QUIT,
            ),
        ).flatMap { it.second }
        copied.values.forEach { setting(it) }
        assertEquals("each left out once", leftOut.size, leftOut.toSet().size)
        assertTrue("in the file or left out, not both", copied.keys.none { it in leftOut })
        assertEquals(SettingRow.entries.toSet(), copied.keys + leftOut)
    }

    /** The other half of the same rule: nothing of a phone's identity, devices or access is in a file it writes. */
    @Test
    fun `an export holds no device, key, token, path or grant`() {
        val put = { file: String, name: String, value: String ->
            context.getSharedPreferences(file, 0).edit().putString(name, value).commit()
        }
        put("appearance", "own_name", "SECRET name")
        put("appearance", "selected_home_device_id", "SECRET device")
        put("send_activity_internal", "token", "SECRET token")
        put("unlock_keys", "key", "SECRET key")
        put("linux_unlock_keys", "key", "SECRET key")
        put("pairing_links", "used", "SECRET link")
        put("ringer", "ring_sound", "content://SECRET/ring")
        put("reconnect", "known_order", "SECRET network")
        context.getSharedPreferences("nectarlink_storage_saf", 0).edit().putStringSet("trees", setOf("content://SECRET/tree")).commit()
        for (file in listOf("mirror_ask", "pc_auto_start", "app_manage")) {
            context.getSharedPreferences(file, 0).edit().putStringSet("pcs", setOf("SECRET pc")).commit()
        }
        ClipboardPeers.setShared(context, "SECRET pc", false)
        val text = SettingsFile.export(context, CoreState(devices = listOf(pc("SECRET pc"), pc("SECRET other"))))

        assertFalse(text, "SECRET" in text)
        val file = JSONObject(text)
        assertEquals(setOf("format", "app", "device", "version", "settings"), file.keys().asSequence().toSet())
        val known = CopiedSettings.all.map { it.key }.toSet()
        assertTrue(file.getJSONObject("settings").keys().asSequence().all { it in known })
    }

    @Test
    fun `a device, key or grant put in a file by hand is not taken`() {
        val settings = found(
            file(
                "own_name" to "Mallory", "selected_home_device_id" to "pc", "unlock" to true, "dev.unlock" to true, "newPc.unlock" to true,
                "newPc.storage" to true, "newPc.remote_input" to true, "newPc.backup" to true, "newPc.contacts_backup" to true,
                "newPc.known_pcs" to JSONArray(listOf("pc")), "elevated" to true, "trees" to JSONArray(listOf("content://x")), "relay" to "https://x",
            ),
        )
        assertTrue(settings.changes.isEmpty())
        assertEquals(13, settings.unknown)
        assertTrue(settings.byHand.isEmpty() && settings.notHere.isEmpty())
    }

    @Test
    fun `only values the app would keep are taken`() {
        assertEquals(mapOf("look.theme" to "graphite"), changes("look.theme" to "graphite", "look.mode" to "dim", "look.color" to 3))
        assertEquals(mapOf("look.homeCardColor" to "#7C3AED"), changes("look.homeCardColor" to "7c3aed"))
        assertTrue(changes("look.homeCardColor" to "red").isEmpty())
        assertTrue(changes("screen.resolution" to 9999, "screen.frameRate" to 29.5, "sound.bufferMs" to 9_000_000_000L).isEmpty())
        assertTrue(changes("screen.touchpadSpeed" to 40, "battery.unplugAt" to 81, "battery.limits" to "true").isEmpty())
        assertTrue(changes("connection.stopLookingMinutes" to 7, "privacy.timelineDays" to 1, "home.pc" to "x", "home.peer" to JSONObject()).isEmpty())
        assertTrue(changes("look.theme" to JSONObject.NULL).isEmpty())
        // A whole number is a speed too, and a fraction comes through as it was written.
        assertEquals(mapOf("screen.touchpadSpeed" to 2.0f), changes("screen.touchpadSpeed" to 2))
        assertEquals("1.1", setting("screen.touchpadSpeed").json(1.1f).toString())
        assertEquals(1.1f, setting("screen.touchpadSpeed").read(1.1))
    }

    @Test
    fun `what this phone can't do is left out and named, never an error`() {
        val old = ThisPhone(ownLanguage = false, wallpaperColors = false, fastestScreen = 60, stylus = false, updatesItself = false)
        val settings = found(
            file(
                "look.language" to "de", "look.wallpaperColors" to false, "screen.frameRate" to 90, "stylus.asPen" to false,
                "updates.channel" to "nightly", "look.mode" to "dark", "future.setting" to 1,
            ),
            old,
        )
        assertEquals(mapOf(setting("look.mode") to "dark"), settings.changes)
        assertEquals(
            setOf("look.language", "look.wallpaperColors", "screen.frameRate", "stylus.asPen", "updates.channel"),
            settings.notHere.map { it.key }.toSet(),
        )
        assertEquals(1, settings.unknown)
        // As the phone already is: nothing to say about it.
        assertTrue(found(file("look.language" to "", "screen.frameRate" to 30), old).notHere.isEmpty())
        assertEquals(mapOf(setting("screen.frameRate") to 60), found(file("screen.frameRate" to 60), old).changes)
    }

    @Test
    fun `the Gamepad's options come over, but not a size it doesn't have`() {
        assertEquals(
            mapOf(
                setting("screen.gamepadSize") to 110,
                setting("screen.gamepadVibration") to false,
                setting("screen.gamepadTriggersPartway") to true,
                setting("screen.gamepadRumble") to false,
                setting("screen.gamepadVisibility") to 54,
            ),
            found(
                file(
                    "screen.gamepadSize" to 110, "screen.gamepadVibration" to false, "screen.gamepadTriggersPartway" to true,
                    "screen.gamepadRumble" to false, "screen.gamepadVisibility" to 54,
                ),
            ).changes,
        )
        // As the app writes it, without what it doesn't know. What isn't an arrangement is left out.
        val mine = """{"parts":{"rb":{"hidden":true}}}"""
        assertEquals(
            mapOf(setting("screen.gamepadArrangement") to mine, setting("screen.gamepadArrangementOverPicture") to mine),
            found(
                file(
                    "screen.gamepadArrangement" to mine,
                    "screen.gamepadArrangementOverPicture" to """{"parts":{"rb":{"hidden":true,"glow":1},"paddle":{}}}""",
                ),
            ).changes,
        )
        assertTrue(found(file("screen.gamepadArrangement" to "[]", "screen.gamepadArrangementOverPicture" to 5)).changes.isEmpty())
        assertTrue(found(file("screen.gamepadSize" to 300, "screen.gamepadVisibility" to 1, "screen.gamepadVibration" to "no")).changes.isEmpty())
    }

    /** Rumble goes by Vibration until it's set: the file says what the app shows, and the other phone ends up with it. */
    @Test
    fun `Rumble comes over as it was, also from and to a phone where it was never set`() {
        val prefs = context.getSharedPreferences(GamepadPrefs.PREFS, 0)
        val now = SettingsNow(context, CoreState())
        val rumble = setting("screen.gamepadRumble")
        val vibration = setting("screen.gamepadVibration")
        fun exported() = JSONObject(SettingsFile.export(context, CoreState()))
        // Vibration was turned off before there was Rumble: the app has it off too.
        prefs.edit().putBoolean(GamepadPrefs.VIBRATION, false).commit()
        assertEquals(false, now.value(rumble))
        assertFalse(exported().getJSONObject("settings").getBoolean(rumble.key))
        // Turned on by itself, it goes in the import with Vibration, though a new phone has it on already.
        prefs.edit().putBoolean(GamepadPrefs.RUMBLE, true).commit()
        val file = exported()
        prefs.edit().clear().commit()
        assertEquals(mapOf(vibration to false, rumble to true), found(file, now = now::value).changes)
        // A file from before Rumble says nothing about it.
        assertEquals(mapOf(vibration to false), found(file(vibration.key to false), now = now::value).changes)
    }

    @Test
    fun `Control PC's pages come over with their texts turned off and named`() {
        val button = PageButton("b1", Act.Typed("Best regards"), name = "Sign")
        val mine = PageKinds.standard().let { all ->
            all.copy(pages = all.pages.map { if (it.id == "slides") it.copy(rows = it.rows + ButtonRow(listOf(button))) else it })
        }
        val settings = found(file("screen.controlPages" to JSONObject(PagesJson.write(mine))))
        assertEquals(listOf("Sign"), settings.turnedOff.map { it.name })
        val pages = checkNotNull(PagesJson.read(settings.changes.getValue(setting("screen.controlPages")) as String))
        assertEquals(Act.Typed("Best regards", off = true), pages.page("slides")?.rows?.last()?.buttons?.single()?.act)
        assertEquals(1, found(file("screen.controlPages" to JSONObject().put("format", 2))).unknown)
        assertTrue(changes("screen.controlPages" to JSONObject(PagesJson.write(PageKinds.standard()))).isEmpty())
        // From this phone itself, with the text still on here: nothing to change.
        PagesStore(context).save(mine)
        val state = CoreState()
        assertEquals(SettingsFound.Settings(emptyMap()), found(JSONObject(SettingsFile.export(context, state)), now = SettingsNow(context, state)::value))
    }

    @Test
    fun `hiding the keyboard goes in a file only when it's not just the maker's default`() {
        val key = "screen.hideKeyboard"
        val now = SettingsNow(context, CoreState())
        val vivo = able.copy(typesWithKeyboardHidden = false)
        assertEquals(listOf(key), CopiedSettings.all.filter { now.offForItsMaker(it, vivo) }.map { it.key })
        assertTrue(CopiedSettings.all.none { now.offForItsMaker(it, able) })
        fun exported() = JSONObject(SettingsFile.export(context, CoreState())).getJSONObject("settings")
        ShadowBuild.setManufacturer("vivo")
        ShadowBuild.setBrand("vivo")
        assertFalse(exported().has(key))
        // Turned off by its owner, it comes along.
        context.getSharedPreferences("soft_keyboard_hider", 0).edit().putBoolean("enabled", false).commit()
        assertFalse(exported().getBoolean(key))
        assertFalse(now.offForItsMaker(setting(key), vivo))
        // And a file that says so, from an older version too, is taken as before.
        assertEquals(mapOf(key to false), found(file(key to false), now = { if (it.key == key) true else defaults(it) }).changes.mapKeys { it.key.key })
    }

    @Test
    fun `a file made by hand with too many pages is read, not tripped over`() {
        val pages = PageKinds.standard()
        val many = pages.copy(pages = List(30) { pages.pages[0].copy(id = "own_$it") })
        assertEquals(1, found(file("screen.controlPages" to JSONObject(PagesJson.write(many)))).changes.size)
    }

    @Test
    fun `a value the app trips over is left out like any it wouldn't take`() {
        val odd = CopiedSetting("x", Place.Language, "", takes = { throw IllegalArgumentException("odd") })
        assertNull(odd.read("anything"))
    }

    @Test
    fun `other files are refused whole`() {
        fun problem(text: String) = SettingsFile.parse(text, able, defaults)
        assertEquals(SettingsFound.Problem.NOT_SETTINGS, problem("not json"))
        assertEquals(SettingsFound.Problem.NOT_SETTINGS, problem("{}"))
        assertEquals(SettingsFound.Problem.NOT_SETTINGS, problem("{\"a\":".repeat(300_000)))
        assertEquals(SettingsFound.Problem.NOT_SETTINGS, read(file().put("app", "Other")))
        assertEquals(SettingsFound.Problem.NOT_SETTINGS, read(file().put("settings", 1)))
        assertEquals(SettingsFound.Problem.NOT_SETTINGS, read(file().put("format", "1")))
        assertEquals(SettingsFound.Problem.NEWER, read(file("look.mode" to "dark").put("format", 2)))
        // The PC app's own settings file (settings/transfer.rs) says no device.
        val pcs = JSONObject().put("format", 1).put("app", "NectarLink").put("version", "0.1.8").put("settings", JSONObject().put("theme", "bloom"))
        assertEquals(SettingsFound.Problem.FROM_PC, read(pcs))
    }

    @Test
    fun `an exported file changes nothing on the phone it's from`() {
        val state = CoreState(timelineRetentionDays = 365u, clipboardHistoryEnabled = false, localsendEnabled = true)
        val now = SettingsNow(context, state)
        val again = found(JSONObject(SettingsFile.export(context, state)), now = now::value)
        assertEquals(SettingsFound.Settings(emptyMap()), again)
    }

    @Test
    fun `a switch for new PCs is off only when it's off for every PC`() {
        fun copied(vararg pcs: Device, key: String) = SettingsNow(context, CoreState(devices = pcs.toList())).copied(setting(key))
        val texts = pc("a", accessOff = setOf("messages", "photos"), mic = false)
        val photos = pc("b", accessOff = setOf("photos"))
        assertEquals(false, copied(texts, photos, key = "newPc.photos"))
        assertEquals(true, copied(texts, photos, key = "newPc.messages"))
        assertEquals(true, copied(texts, photos, key = "newPc.mic"))
        assertEquals(false, copied(texts, key = "newPc.mic"))
        ClipboardPeers.setShared(context, "a", false)
        assertEquals(false, copied(texts, key = "newPc.clipboard_share"))
        assertEquals(false, copied(texts, key = "newPc.ask_for_screen"))
        assertEquals("without a PC, as a new one starts here", true, copied(key = "newPc.photos"))
    }

    @Test
    fun `a Home layout comes back as the app would read it`() {
        val own = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC).let { layout -> layout.copy(cards = layout.cards.reversed()) }
        val text = HomeLayoutRules.toJson(HomeLayoutRules.normalizeLoaded(own, HomeDeviceKind.PC).first)
        assertEquals(mapOf("home.pc" to text), changes("home.pc" to JSONObject(text).put("extra", "SECRET")))
        assertNull(setting("home.pc").read(text))
    }

    @Test
    fun `keeping the Timeline for less time is told apart`() {
        assertTrue(CopiedSettings.timelineShrinks(now = 90, then = 30))
        assertTrue(CopiedSettings.timelineShrinks(now = 0, then = 365))
        assertFalse(CopiedSettings.timelineShrinks(now = 90, then = 0))
        assertFalse(CopiedSettings.timelineShrinks(now = 30, then = 90))
    }
}
