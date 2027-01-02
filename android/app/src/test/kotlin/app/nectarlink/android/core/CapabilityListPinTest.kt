// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.Manifest
import android.app.AppOpsManager
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Event
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import app.nectarlink.core.PairedDevice
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowBiometricManager
import org.robolectric.shadows.ShadowEnvironment

/**
 * The exact capability IDs this phone advertises to PCs, as golden lists
 * (W0-CAP-PIN), before `S-CAP-AND` moves them to generated constants.
 *
 * The list is [phoneCapabilities]; Core.capabilities() gives it what the phone and
 * Elevated say. That one is private and Core can't be built in a unit test (its
 * constructor reaches a dozen Android services), so a Core is made without its
 * constructor and given only what capabilities() reads: the context, the state
 * and the toggles. Elevated's helper is faked through its private fields. Any
 * change to one ID, or to the order IDs are sent in, fails here.
 *
 * Two device setups are pinned (nothing granted, and everything a Robolectric
 * phone can grant), each for the build the tests run on: [notPlay] and
 * [onlyPlay] mark what differs in the Play build. Every ID the builders name is
 * pinned too, for the ones only another device reaches (HarmonyOS, HEVC).
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CapabilityListPinTest {
    private val app: Application get() = RuntimeEnvironment.getApplication()

    private fun elevatedField(name: String) =
        Elevated::class.java.getDeclaredField(name).apply { isAccessible = true }

    @Before
    fun nothingGranted() {
        setFeatures(false)
        // Android 15's Environment.isExternalStorageManager() reads the first external
        // dir, which Robolectric has none of until one is added.
        ShadowEnvironment.addExternalDir("emulated-0")
        allFilesAccess(false)
        writeSettings(false)
        strongBiometric(false)
    }

    /** "Modify system settings" (`WRITE_SETTINGS`' app op), which Settings.System.canWrite checks. */
    private fun writeSettings(on: Boolean) {
        shadowOf(app.getSystemService(AppOpsManager::class.java)).setMode(
            "android:write_settings",
            android.os.Process.myUid(),
            app.opPackageName,
            if (on) AppOpsManager.MODE_ALLOWED else AppOpsManager.MODE_IGNORED,
        )
    }

    /** A strong biometric enrolled, which unlocking a PC with this phone needs. */
    private fun strongBiometric(on: Boolean) {
        val biometrics = Shadow.extract<ShadowBiometricManager>(app.getSystemService(BiometricManager::class.java))
        biometrics.setCanAuthenticate(on)
        // 0 is Authenticators.EMPTY_SET, hidden from apps.
        biometrics.setAuthenticatorType(if (on) BiometricManager.Authenticators.BIOMETRIC_STRONG else 0)
    }

    /** All files access (`MANAGE_EXTERNAL_STORAGE`'s app op), which the shadow allows unless told. */
    private fun allFilesAccess(on: Boolean) {
        shadowOf(app.getSystemService(AppOpsManager::class.java)).setMode(
            "android:manage_external_storage",
            app.applicationInfo.uid,
            app.packageName,
            if (on) AppOpsManager.MODE_ALLOWED else AppOpsManager.MODE_IGNORED,
        )
    }

    @After
    fun noHelper() {
        elevatedField("input").set(null, null)
        elevatedField("helper").set(null, null)
        elevatedField("socket").set(null, null)
        elevatedField("pickupSocket").set(null, null)
        elevatedField("callAudioSupported").set(null, false)
        Disclosures.stopSharingApps(app)
    }

    private val features = listOf(
        PackageManager.FEATURE_MICROPHONE,
        PackageManager.FEATURE_CAMERA_ANY,
        PackageManager.FEATURE_TELEPHONY,
        PackageManager.FEATURE_TELEPHONY_MESSAGING,
        PackageManager.FEATURE_ACTIVITIES_ON_SECONDARY_DISPLAYS,
    )

    private fun setFeatures(on: Boolean) {
        val pm = shadowOf(app.packageManager)
        features.forEach { pm.setSystemFeature(it, on) }
    }

    /** A running shell helper, as Elevated sees one: its port, its line, and its answers. */
    private fun fakeHelper() {
        elevatedField("input").set(null, java.io.StringWriter())
        elevatedField("helper").set(null, 40_000 to "token")
        val socket = java.net.Socket()
        elevatedField("socket").set(null, socket)
        // The helper said it reads the touchscreen (#1424).
        elevatedField("pickupSocket").set(null, socket)
        elevatedField("callAudioSupported").set(null, true)
    }

    /** A Core with only what capabilities() reads, without running its constructor. */
    private fun core(photoAccess: Boolean = false, beaconSetupUntilMs: Long = 0L): Core {
        val unsafeField = Class.forName("sun.misc.Unsafe").getDeclaredField("theUnsafe").apply { isAccessible = true }
        val unsafe = unsafeField.get(null)
        val core = unsafe.javaClass.getMethod("allocateInstance", Class::class.java).invoke(unsafe, Core::class.java) as Core
        fun set(name: String, value: Any?) =
            Core::class.java.getDeclaredField(name).apply { isAccessible = true }.set(core, value)
        set("context", app as Context)
        set("_state", MutableStateFlow(CoreState(photoAccess = photoAccess)))
        set("toggles", PhoneToggles(app, onChanged = {}, onCapabilitiesChanged = {}))
        set("beaconSetupUntilMs", beaconSetupUntilMs)
        return core
    }

    @Suppress("UNCHECKED_CAST")
    private fun Core.advertised(notificationAccess: Boolean): List<String> =
        Core::class.java.getDeclaredMethod("capabilities", Boolean::class.javaPrimitiveType)
            .apply { isAccessible = true }
            .invoke(this, notificationAccess) as List<String>

    private fun assertGolden(expected: List<String>, actual: List<String>) {
        assertEquals(
            "capability list changed; actual:\n" + actual.joinToString(",\n") { "\"$it\"" },
            expected,
            actual,
        )
        assertEquals("no ID twice", actual.size, actual.toSet().size)
    }

    private val github = BuildConfig.STORE == "github"

    /** What the Play build must never offer a PC. */
    private fun notPlay(vararg ids: String) = if (BuildConfig.PLAY) emptyList() else ids.toList()

    /** What only the Play build offers: the phone asks first. */
    private fun onlyPlay(vararg ids: String) = if (BuildConfig.PLAY) ids.toList() else emptyList()

    @Test
    fun withNothingGranted() {
        assertGolden(
            listOf(
                "clip.write",
                "clip.share",
                "mirror.capture",
                "mirror.view",
                "perm.ask",
                "wifi.join",
                "media.watch",
                "mirror.capture.phone",
                "mirror.view.phone",
                "mirror.run",
                "notify.show",
                "input.rumble",
                "wallpaper.send",
                "toggles.read",
                "toggles.ringer",
                "toggles.volume",
                "toggles.volumes",
                "toggles.pc_active.opt_in",
                "call.audio.test",
            ) + (if (github) listOf("backup.read", "backup.contacts") else emptyList()) + listOf(
                "mirror.audio.playback",
                "mirror.sound",
                "mirror.volume",
            ),
            core().advertised(notificationAccess = false),
        )
    }

    @Test
    fun withEverythingGrantedAndTheHelperRunning() {
        setFeatures(true)
        shadowOf(app).grantPermissions(
            Manifest.permission.READ_PHONE_STATE,
            Manifest.permission.ANSWER_PHONE_CALLS,
            Manifest.permission.READ_CALL_LOG,
            Manifest.permission.CALL_PHONE,
            Manifest.permission.READ_CONTACTS,
            Manifest.permission.READ_SMS,
            Manifest.permission.SEND_SMS,
            Manifest.permission.CAMERA,
            Manifest.permission.ACCESS_MEDIA_LOCATION,
        )
        app.getSharedPreferences("appearance", Context.MODE_PRIVATE).edit()
            .putBoolean("quiet_while_using_pc", true).commit()
        allFilesAccess(true)
        writeSettings(true)
        strongBiometric(true)
        fakeHelper()
        // Continue on the Play build's page about the installed apps list.
        Disclosures.answer(app, Disclosures.Ask(listOf(Disclosures.Kind.Apps)) {}, continued = true)

        assertGolden(
            listOf(
                "clip.write",
                "clip.share",
                "mirror.capture",
                "mirror.view",
                "perm.ask",
                "wifi.join",
                "media.watch",
                "mirror.capture.phone",
                "mirror.view.phone",
                "mirror.run",
                "notify.show",
                "input.rumble",
                "wallpaper.send",
                "mic.stream",
                "toggles.read",
                "toggles.ringer",
                "toggles.volume",
                "toggles.volumes",
                "toggles.brightness",
                "toggles.auto_brightness",
                "toggles.wifi",
                "toggles.bluetooth",
                "toggles.location",
                "toggles.pc_active.opt_in",
                "toggles.pc_active.want",
                "notify.mirror",
                "notify.reply",
                "notify.live",
                "media.control",
            ) + notPlay("notify.sensitive") + listOf(
                "photos.read",
                "photos.stream",
                "photos.trash-check",
                "photos.place",
            ) + notPlay("photos.trash") + onlyPlay("photos.delete.ask") + listOf(
                "call.state",
                "call.control",
                "call.incall",
                "call.audio",
                "call.audio.app",
                "call.audio.test",
                "call.log",
                "call.dial",
                "call.sims",
                "contacts.read",
                "sms.read",
                "sms.history",
                "sms.send",
                "sms.sims",
                "sms.group",
                // The Play build marks texts read only with notification access, which no
                // Robolectric phone has, and never writes the phone's messages itself.
            ) + notPlay("sms.mark_read", "sms.mark_unread", "sms.delete") +
                (if (github) listOf("backup.read", "backup.contacts") else emptyList()) +
                // All files access; the Play build has only the folders picked for it.
                notPlay("storage.read", "storage.write", "storage.thumb") + listOf(
                "unlock.key",
                "unlock.linux.key",
                "input.secure_desktop",
                "beacon.wake",
                "camera.stream",
                "camera.controls",
                "camera.capture",
                "mirror.input",
                "mirror.lock",
                "input.inject",
                "clip.read.auto",
                "mirror.virtual_display",
                "mirror.resize.dpi",
                "mirror.app_profiles",
                "mirror.app_continue",
                "mirror.notification_link",
                "mirror.apps.uninstall",
            ) + onlyPlay("mirror.apps.uninstall.ask") + notPlay("mirror.apps.manage", "mirror.apps.all") + listOf(
                "mirror.apps.icons",
                "mirror.touch.multi",
                "mirror.input.mouse",
                "mirror.resume",
                "mirror.pointer",
                "mirror.pointer.motion",
                "mirror.pointer.edges",
            ) + notPlay("mirror.screen.pickup") + listOf(
                "mirror.audio.playback",
                "mirror.sound",
                "mirror.volume",
            ),
            core(photoAccess = true, beaconSetupUntilMs = Long.MAX_VALUE).advertised(notificationAccess = true),
        )
    }

    /** A PC's Move goes by these, 0.1.7's too: offered neither, it stops before it copies anything. */
    @Test
    @Config(sdk = [32])
    fun aPhoneThatCantReadWherePhotosWereTakenOffersNoWayToTheTrash() {
        fun photos() = core(photoAccess = true).advertised(notificationAccess = false).filter { it.startsWith("photos.") }
        allFilesAccess(true)
        assertEquals(listOf("photos.read", "photos.stream", "photos.trash-check"), photos())
        shadowOf(app).grantPermissions(Manifest.permission.ACCESS_MEDIA_LOCATION)
        assertEquals(
            listOf("photos.read", "photos.stream", "photos.trash-check", "photos.place") +
                notPlay("photos.trash") + onlyPlay("photos.delete.ask"),
            photos(),
        )
    }

    @Test
    fun whatAHuaweiPhoneAdds() {
        assertEquals(listOf("os.harmony", "input.assist_blocked"), HarmonyOs.capabilities(HarmonyOs.Kind.NEXT, assistBlocked = true))
    }

    @Test
    fun theCompanionsGroups() {
        fun constant(name: String): Any? =
            Core::class.java.getDeclaredField(name).apply { isAccessible = true }.get(null)
        assertEquals(listOf("clip.write", "clip.share", "mirror.capture", "mirror.view"), CLIPBOARD_CAPABILITIES)
        assertEquals(listOf("notify.mirror", "notify.reply", "notify.live"), NOTIFICATION_CAPABILITIES)
        assertEquals(listOf("media.control"), MEDIA_CAPABILITIES)
        assertEquals(listOf("photos.read", "photos.stream", "photos.trash-check"), PHOTO_CAPABILITIES)
        assertEquals("backup.read", BACKUP_CAPABILITY)
        assertEquals("beacon.wake", BEACON_WAKE)
        // What this phone checks a PC offers.
        assertEquals("chat.messages", constant("CHAT_CAPABILITY"))
        assertEquals("mirror.audio.opus", constant("MIRROR_AUDIO_OPUS"))
    }

    // ---- Every ID the builders name, in order, from CapabilityIds ----

    private fun source(path: String): String =
        listOf(File("src/main/kotlin/$path"), File("app/src/main/kotlin/$path"))
            .first { it.isFile }
            .readText()

    /** The lines of the function starting with [signature], up to the next declaration at class level. */
    private fun functionBody(path: String, signature: String): String {
        val lines = source(path).lines()
        val start = lines.indexOfFirst { it.trim().startsWith(signature) }
        assertTrue("$signature not found in $path", start >= 0)
        val indent = lines[start].takeWhile { it == ' ' }
        val end = (start + 1 until lines.size).firstOrNull { i ->
            val line = lines[i]
            line.isNotBlank() && line.startsWith(indent) && !line.startsWith("$indent ") && !line.startsWith("$indent)")
        } ?: lines.size
        return lines.subList(start, end).joinToString("\n")
    }

    /** A capability ID written as a string, which the builders must no longer hold. */
    private val literal = Regex("\"([a-z][a-z0-9_\\-]*(?:\\.[a-z0-9_\\-]+)+)\"")

    private val constant = Regex("\\bCapabilityIds\\.([A-Z][A-Z0-9_]*)\\b")

    /**
     * The IDs [body] names through CapabilityIds, in order. A name the generated
     * file doesn't have fails here, and so does any ID still written as a string.
     */
    private fun ids(path: String, body: String): List<String> {
        assertEquals("$path: an ID written as a string, not a CapabilityIds constant", emptyList<String>(),
            literal.findAll(body).map { it.groupValues[1] }.toList())
        return constant.findAll(body).map { match ->
            val name = match.groupValues[1]
            val field = runCatching { CapabilityIds::class.java.getField(name) }.getOrNull()
            assertTrue("$path: CapabilityIds.$name is not in the generated file", field != null)
            val value = field!!.get(null) as String
            assertTrue("$path: $value is not in CapabilityIds.ALL", value in CapabilityIds.ALL)
            value
        }.toList()
    }

    private fun builderIds(path: String, signature: String) = ids(path, functionBody(path, signature))

    @Test
    fun everyIdTheCoreBuilderNamesInOrder() {
        // Was a check of the ID string literals in this function (W0-CAP-PIN); since
        // S-CAP-AND the same IDs, in the same order, come from CapabilityIds.
        assertEquals(
            listOf(
                "wifi.join", "media.watch", "mirror.capture.phone", "mirror.view.phone", "mirror.run", "notify.show", "input.rumble", "mic.stream", "notify.sensitive", "photos.place", "photos.trash",
                "photos.delete.ask", "call.state", "call.control", "call.incall", "call.audio",
                "call.audio.app", "call.audio.test", "call.log", "call.dial", "call.sims", "contacts.read",
                "sms.read", "sms.history", "sms.send", "sms.sims", "sms.group", "sms.mark_read",
                "sms.mark_unread", "sms.delete", "backup.contacts", "unlock.key", "unlock.linux.key", "input.secure_desktop", "camera.stream", "camera.controls",
                "camera.capture", "mirror.input", "mirror.lock", "input.inject", "clip.read.auto", "mirror.virtual_display",
                "mirror.resize.dpi", "mirror.app_profiles", "mirror.app_continue", "mirror.desktop", "mirror.notification_link", "mirror.apps.uninstall", "mirror.apps.uninstall.ask",
                "mirror.apps.uninstall", "mirror.apps.manage", "mirror.apps.all", "mirror.apps.icons", "mirror.touch.multi", "mirror.input.mouse", "mirror.resume", "mirror.pointer", "mirror.pointer.motion", "mirror.pointer.edges",
                "mirror.screen.pickup", "mirror.audio.playback", "mirror.sound", "mirror.volume", "mirror.decode.hevc",
            ),
            builderIds("app/nectarlink/android/core/PhoneCapabilities.kt", "internal fun phoneCapabilities("),
        )
    }

    @Test
    fun everyIdTheTogglesAndStorageBuildersName() {
        assertEquals(
            listOf(
                "toggles.read", "toggles.ringer", "toggles.volume", "toggles.volumes", "toggles.flashlight", "toggles.dnd",
                "toggles.brightness", "toggles.auto_brightness", "toggles.wifi", "toggles.bluetooth", "toggles.location",
            ),
            builderIds("app/nectarlink/android/toggles/PhoneToggles.kt", "fun capabilities(): List<String>"),
        )
        assertEquals(
            listOf("storage.read", "storage.write", "storage.thumb"),
            builderIds("app/nectarlink/android/storage/PhoneStorage.kt", "fun capabilities(context: Context): List<String>"),
        )
    }

    /** The source line declaring [declaration] in [path]. */
    private fun declaration(path: String, declaration: String): String {
        val line = source(path).lines().firstOrNull { it.trim().startsWith(declaration) }
        assertTrue("$declaration not found in $path", line != null)
        return line!!
    }

    @Test
    fun theGroupConstantsComeFromCapabilityIds() {
        val core = "app/nectarlink/android/core/Core.kt"
        val offered = "app/nectarlink/android/core/PhoneCapabilities.kt"
        val groups = listOf(
            offered to "internal const val BEACON_WAKE",
            core to "const val CHAT_CAPABILITY",
            core to "const val MIRROR_AUDIO_OPUS",
            offered to "internal val NOTIFICATION_CAPABILITIES",
            offered to "internal val MEDIA_CAPABILITIES",
            offered to "internal const val BACKUP_CAPABILITY",
            offered to "internal val CLIPBOARD_CAPABILITIES",
            offered to "internal val PHOTO_CAPABILITIES",
            "app/nectarlink/android/toggles/PhoneToggles.kt" to "internal const val CAP_PC_ACTIVE_OPT_IN",
            "app/nectarlink/android/toggles/PhoneToggles.kt" to "internal const val CAP_PC_ACTIVE_WANT",
            "app/nectarlink/android/core/HarmonyOs.kt" to "const val CAP_HARMONY",
            "app/nectarlink/android/core/HarmonyOs.kt" to "const val CAP_ASSIST_BLOCKED",
            "app/nectarlink/android/notifications/PermissionAsks.kt" to "const val CAPABILITY",
            "app/nectarlink/android/wallpaper/PhoneWallpaper.kt" to "const val CAPABILITY",
        )
        for ((path, name) in groups) {
            val line = declaration(path, name)
            assertTrue("$path: $name names no CapabilityIds constant", ids(path, line).isNotEmpty())
        }
    }

    // ---- A PC that sends no list (an older one) ----

    @Test
    fun aPcThatOffersNothingHasNoFeature() {
        val pc = PairedDevice(
            id = "pc",
            info = DeviceInfo("Desk", DeviceKind.DESKTOP, "windows", "0.1.0", null, null),
            pairedAt = 1,
            link = Link.Online(relayed = false, usb = false, rttMs = 5u),
            canWake = false,
            reconnect = true,
        )
        var state = CoreState().reduce(Event.DeviceAdded(pc))
        // Before any list arrives, and after an empty one: nothing is available.
        assertEquals(emptyList<Feature>(), state.device("pc")!!.features)
        assertFalse(state.device("pc")!!.has("files.send"))

        state = state.reduce(Event.Capabilities("pc", listOf(Feature("files.send", FeatureStatus.Available))))
        assertTrue(state.device("pc")!!.has("files.send"))

        state = state.reduce(Event.Capabilities("pc", emptyList()))
        assertEquals(emptyList<Feature>(), state.device("pc")!!.features)
        assertFalse(state.device("pc")!!.has("files.send"))
        assertFalse(state.device("pc")!!.usable("files.send"))
    }
}
