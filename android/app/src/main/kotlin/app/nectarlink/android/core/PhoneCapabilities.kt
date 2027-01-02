// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.calls.CallCompanion
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.companion.PcCompanion
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.mirror.ScreenEncoder
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.notifications.PermissionAsks
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.unlock.FingerCheck
import app.nectarlink.android.unlock.UnlockKeys
import app.nectarlink.android.wallpaper.PhoneWallpaper
import app.nectarlink.android.webcam.WebcamService
import app.nectarlink.services.client.NectarlinkServiceContract

/** Offered while "Wake when PC is nearby" is set up (`nectarlink_core::beacon::WAKE`). */
internal const val BEACON_WAKE = CapabilityIds.BEACON_WAKE

/** Offered while notification access is granted (docs/protocol/capabilities.md). */
internal val NOTIFICATION_CAPABILITIES = listOf(CapabilityIds.NOTIFY_MIRROR, CapabilityIds.NOTIFY_REPLY, CapabilityIds.NOTIFY_LIVE)

/** Sharing this phone's players, which also needs notification access. */
internal val MEDIA_CAPABILITIES = listOf(CapabilityIds.MEDIA_CONTROL)

/** Offered so a PC can back up texts and calls once it's allowed (docs/protocol/backup.md). */
internal const val BACKUP_CAPABILITY = CapabilityIds.BACKUP_READ

/** Accepting the PC's clipboard, and sending this one when asked. */
internal val CLIPBOARD_CAPABILITIES = listOf(CapabilityIds.CLIP_WRITE, CapabilityIds.CLIP_SHARE, CapabilityIds.MIRROR_CAPTURE, CapabilityIds.MIRROR_VIEW)

/** With access to the phone's photos. */
internal val PHOTO_CAPABILITIES = listOf(CapabilityIds.PHOTOS_READ, CapabilityIds.PHOTOS_STREAM, CapabilityIds.PHOTOS_TRASH_CHECK)

/**
 * What of the phone itself decides what it offers PCs: its parts and its permissions, each as
 * finely as a capability needs it ([PhoneAccess] is what the app's screens show of them).
 */
internal data class PhoneAnswers(
    val microphone: Boolean,
    val camera: Boolean,
    val cameraAllowed: Boolean,
    /** The quick settings a PC can see and change. */
    val toggles: List<String>,
    /** What the PCs were told of notification access, or are told now. */
    val notificationAccess: Boolean,
    /** Whether Android lists the notification listener as allowed right now. */
    val listenerAllowed: Boolean,
    val readsSensitive: Boolean,
    /** Photo access as the app last saw it: the photos themselves follow the same. */
    val photoAccess: Boolean,
    val readsPhotoPlaces: Boolean,
    val trashesPhotos: Boolean,
    val followsCalls: Boolean,
    val controlsCalls: Boolean,
    /** Mute, hold and the like in a call ([CallCompanion]). */
    val managesCalls: Boolean,
    val readsCallLog: Boolean,
    val dials: Boolean,
    val listsCallSims: Boolean,
    val readsContacts: Boolean,
    val readsTexts: Boolean,
    val sendsTexts: Boolean,
    val listsTextSims: Boolean,
    val sendsGroupTexts: Boolean,
    /** What a PC may do with the phone's files. */
    val storage: List<String>,
    val unlocksPcs: Boolean,
    val checksFinger: Boolean,
    val wantsBeacon: Boolean,
    val assistRunning: Boolean,
    /** The Play build's page about the installed apps list was accepted; never in the others. */
    val sharesAppList: Boolean,
    val decodesHevc: Boolean,
    val harmony: List<String>,
) {
    companion object {
        /** Asks Android for each; off the main thread. */
        fun read(
            context: Context,
            notificationAccess: Boolean,
            photoAccess: Boolean,
            beaconSetupUntilMs: Long,
            toggles: List<String>,
        ): PhoneAnswers = PhoneAnswers(
            microphone = context.packageManager.hasSystemFeature(PackageManager.FEATURE_MICROPHONE),
            camera = context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY),
            cameraAllowed = WebcamService.hasPermission(context),
            toggles = toggles,
            notificationAccess = notificationAccess,
            listenerAllowed = NotificationListener.hasAccess(context),
            readsSensitive = NotificationListener.canReadSensitive(context),
            photoAccess = photoAccess,
            readsPhotoPlaces = RecentPhotos.readsPlaces(context),
            trashesPhotos = RecentPhotos.canTrash(),
            followsCalls = PhoneCalls.canFollow(context),
            controlsCalls = PhoneCalls.canControl(context),
            managesCalls = CallCompanion.allowed(context),
            readsCallLog = PhoneCalls.canReadLog(context),
            dials = PhoneCalls.canDial(context),
            listsCallSims = PhoneCalls.canListSims(context),
            readsContacts = PhoneContacts.canRead(context),
            readsTexts = PhoneSms.canRead(context),
            sendsTexts = PhoneSms.canSend(context),
            listsTextSims = PhoneSms.canListSims(context),
            sendsGroupTexts = PhoneSms.canSendGroup(context),
            storage = PhoneStorage.capabilities(context),
            unlocksPcs = UnlockKeys.supported(context),
            checksFinger = FingerCheck.supported(context),
            wantsBeacon = PcCompanion.wantsBeacon(
                PcCompanion.isAssociated(context),
                beaconSetupUntilMs,
                SystemClock.elapsedRealtime(),
            ),
            assistRunning = InputService.running,
            sharesAppList = BuildConfig.PLAY && Disclosures.appsShared(context),
            decodesHevc = ScreenEncoder.supportsHevcDecoder(),
            harmony = HarmonyOs.capabilities(context),
        )
    }
}

/** What [Elevated] can do now, through its helper or a ROM's service. */
internal data class ElevatedAnswers(
    val helperRunning: Boolean,
    val input: Boolean,
    val pointerFlow: Boolean,
    val pointerAtAnyEdge: Boolean,
    val multiTouch: Boolean,
    val mouse: Boolean,
    val clipboardSync: Boolean,
    val screenMirror: Boolean,
    val deviceAudio: Boolean,
    val callAudio: Boolean,
    val appCallAudio: Boolean,
    /** Apps can run in windows of their own on a PC: the helper's displays, where Android allows them. */
    val appWindows: Boolean,
    val appProfiles: Boolean,
    val appContinue: Boolean,
    val desktop: Boolean,
    val appManage: Boolean,
    val watchesPickup: Boolean,
) {
    companion object {
        fun read(context: Context): ElevatedAnswers {
            val appWindows = Elevated.hasCapability(NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY) &&
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
                context.packageManager.hasSystemFeature(PackageManager.FEATURE_ACTIVITIES_ON_SECONDARY_DISPLAYS)
            return ElevatedAnswers(
                helperRunning = Elevated.helperRunning,
                input = Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION),
                pointerFlow = Elevated.hasCapability(NectarlinkServiceContract.CAP_POINTER_FLOW),
                pointerAtAnyEdge = Elevated.takesPointerAtAnyEdge,
                multiTouch = Elevated.supportsMultiTouch,
                mouse = Elevated.supportsMouse,
                clipboardSync = Elevated.hasCapability(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC),
                screenMirror = Elevated.hasCapability(NectarlinkServiceContract.CAP_SCREEN_MIRROR),
                deviceAudio = Elevated.hasCapability(NectarlinkServiceContract.CAP_DEVICE_AUDIO),
                callAudio = Elevated.hasCapability(NectarlinkServiceContract.CAP_CALL_AUDIO) && Elevated.callAudioSupported,
                appCallAudio = Elevated.appCallAudioAvailable,
                appWindows = appWindows,
                appProfiles = Elevated.supportsAppProfiles,
                appContinue = Elevated.supportsAppContinue,
                desktop = appWindows && Elevated.supportsDesktop(context),
                appManage = Elevated.supportsAppManage,
                watchesPickup = Elevated.watchesPickup,
            )
        }
    }
}

/** What of the build and Android's version decides it. */
internal data class PhoneBuild(
    val play: Boolean = BuildConfig.PLAY,
    val backup: Boolean = StoreCapabilities.backup(),
    val sdk: Int = Build.VERSION.SDK_INT,
)

/** What this phone offers PCs (docs/protocol/capabilities.md). */
internal fun phoneCapabilities(phone: PhoneAnswers, elevated: ElevatedAnswers, build: PhoneBuild): List<String> =
    CLIPBOARD_CAPABILITIES +
        // A PC can ask the user to allow something here (perm.ask).
        listOf(PermissionAsks.CAPABILITY) +
        // Asks here about a Wi-Fi network a PC shares (#1781).
        listOf(CapabilityIds.WIFI_JOIN) +
        // Play on phone: shows a PC's playback, streamed from the PC.
        listOf(CapabilityIds.MEDIA_WATCH) +
        // Another phone or tablet can ask for this one's screen (#1775); someone here answers each time.
        listOf(CapabilityIds.MIRROR_CAPTURE_PHONE, CapabilityIds.MIRROR_VIEW_PHONE) +
        // Knows which mirroring a stop is for ([app.nectarlink.android.mirror.endedBy]).
        listOf(CapabilityIds.MIRROR_RUN) +
        // Shows a paired phone's or tablet's notifications.
        listOf(CapabilityIds.NOTIFY_SHOW) +
        // Vibrates as a game on the PC asks this phone's Gamepad to (#741).
        listOf(CapabilityIds.INPUT_RUMBLE) +
        // Sends its home-screen wallpaper to a PC that shows it, or says why it can't.
        listOf(PhoneWallpaper.CAPABILITY) +
        // Phone as microphone: asks for the permission when a PC first wants it.
        (if (phone.microphone) listOf(CapabilityIds.MIC_STREAM) else emptyList()) +
        phone.toggles +
        (if (phone.notificationAccess) NOTIFICATION_CAPABILITIES + MEDIA_CAPABILITIES else emptyList()) +
        // Not in the Play build where it would rest on an app op (StoreCapabilities).
        (if (StoreCapabilities.notifySensitive(phone.notificationAccess, phone.readsSensitive, build.play, build.sdk)) listOf(CapabilityIds.NOTIFY_SENSITIVE) else emptyList()) +
        (if (phone.photoAccess) PHOTO_CAPABILITIES else emptyList()) +
        // Without the place photos were taken, a PC's copy isn't whole: it isn't offered the
        // trash then, so its Move (0.1.7 too) stops before it copies anything. Delete still works.
        (if (phone.photoAccess && phone.readsPhotoPlaces) listOf(CapabilityIds.PHOTOS_PLACE) else emptyList()) +
        (if (phone.photoAccess && phone.trashesPhotos && phone.readsPhotoPlaces) listOf(CapabilityIds.PHOTOS_TRASH) else emptyList()) +
        // The Play build moves photos a PC deletes to the trash only after Android asks on
        // the phone (Android 11 and later): the PC says to look there instead of "needs All files access".
        (if (StoreCapabilities.photosDeleteAsk(phone.photoAccess && phone.readsPhotoPlaces, build.play, build.sdk)) listOf(CapabilityIds.PHOTOS_DELETE_ASK) else emptyList()) +
        (if (phone.followsCalls) listOf(CapabilityIds.CALL_STATE) else emptyList()) +
        (if (phone.controlsCalls) listOf(CapabilityIds.CALL_CONTROL) else emptyList()) +
        (if (phone.controlsCalls && phone.managesCalls) listOf(CapabilityIds.CALL_INCALL) else emptyList()) +
        // A call's sound on the PC: only where the Elevated helper found it can reach it
        // (Android 13+ and the phone's audio HAL), so PCs show no button that can't work.
        (if (phone.controlsCalls && elevated.callAudio) {
            listOf(CapabilityIds.CALL_AUDIO)
        } else {
            emptyList()
        }) +
        // An app's voice chat on a PC: the Elevated helper sets up its audio policy (Android 13+).
        (if (build.sdk >= Build.VERSION_CODES.TIRAMISU && elevated.appCallAudio) {
            listOf(CapabilityIds.CALL_AUDIO_APP)
        } else {
            emptyList()
        }) +
        // A PC's "Test call audio": plays its microphone on the speaker and sends it back. Needs no call and no Elevated.
        listOf(CapabilityIds.CALL_AUDIO_TEST) +
        (if (phone.readsCallLog) listOf(CapabilityIds.CALL_LOG) else emptyList()) +
        (if (phone.dials) listOf(CapabilityIds.CALL_DIAL) else emptyList()) +
        (if (phone.listsCallSims) listOf(CapabilityIds.CALL_SIMS) else emptyList()) +
        (if (phone.readsContacts) listOf(CapabilityIds.CONTACTS_READ) else emptyList()) +
        (if (phone.readsTexts) listOf(CapabilityIds.SMS_READ, CapabilityIds.SMS_HISTORY) else emptyList()) +
        (if (phone.sendsTexts) listOf(CapabilityIds.SMS_SEND) else emptyList()) +
        (if (phone.sendsTexts && phone.listsTextSims) listOf(CapabilityIds.SMS_SIMS) else emptyList()) +
        // One group text to several numbers (#720): an MMS, so a phone that texts.
        (if (phone.sendsGroupTexts) listOf(CapabilityIds.SMS_GROUP) else emptyList()) +
        // Marking texts read goes through the messaging app's own notification button (notification access), and the Elevated helper
        // also writes the phone's messages: Android lets only the default SMS app (or the shell) change them, and the app keeps its own state.
        // The Play build marks texts read only through the messaging app's own button.
        (if (phone.readsTexts && ((elevated.helperRunning && !build.play) || phone.listenerAllowed)) listOf(CapabilityIds.SMS_MARK_READ) else emptyList()) +
        // Marking texts unread and deleting them only the Elevated helper can do, in the phone's messages: Android lets only the
        // default SMS app (or the shell) change them. Deleting asks the PC's user each time.
        // Not in the Play build, which doesn't write the phone's messages as the shell.
        (if (phone.readsTexts && elevated.helperRunning && !build.play) listOf(CapabilityIds.SMS_MARK_UNREAD, CapabilityIds.SMS_DELETE) else emptyList()) +
        // A PC's backup of texts and calls (#755), and of contacts (#1591): read-only, each behind a switch of its own for that PC (off by default).
        // The core refuses requests when not offered, even with a saved GitHub toggle.
        (if (build.backup) listOf(BACKUP_CAPABILITY, CapabilityIds.BACKUP_CONTACTS) else emptyList()) +
        phone.storage +
        // Unlock a Windows or Linux PC with a strong biometric.
        (if (phone.unlocksPcs) {
            listOf(CapabilityIds.UNLOCK_KEY, CapabilityIds.UNLOCK_LINUX_KEY)
        } else {
            emptyList()
        }) +
        // Answering a PC's administrator prompts: with a finger, never a face.
        (if (phone.checksFinger) listOf(CapabilityIds.INPUT_SECURE_DESKTOP) else emptyList()) +
        // Wakes when a PC's Bluetooth beacon is near, or is being set up to: that PC broadcasts it then.
        (if (phone.wantsBeacon) {
            listOf(BEACON_WAKE)
        } else {
            emptyList()
        }) +
        (if (phone.cameraAllowed) listOf(CapabilityIds.CAMERA_STREAM, CapabilityIds.CAMERA_CONTROLS) else emptyList()) +
        (if (phone.camera) listOf(CapabilityIds.CAMERA_CAPTURE) else emptyList()) +
        (if (phone.assistRunning || elevated.input) {
            listOf(CapabilityIds.MIRROR_INPUT)
        } else {
            emptyList()
        }) +
        // A PC's shortcut that locks the phone without showing its screen (#1633). Assist
        // can lock it from Android 9.
        (if (elevated.input || (phone.assistRunning && build.sdk >= Build.VERSION_CODES.P)) {
            listOf(CapabilityIds.MIRROR_LOCK)
        } else {
            emptyList()
        }) +
        // Another phone's touchpad and keyboard here (#651): a pointer of this
        // device's own, which needs the Elevated helper.
        (if (elevated.pointerFlow && elevated.input) {
            listOf(CapabilityIds.INPUT_INJECT)
        } else {
            emptyList()
        }) +
        (if (elevated.clipboardSync) listOf(CapabilityIds.CLIP_READ_AUTO) else emptyList()) +
        // Apps in windows of their own run on displays the Elevated helper makes,
        // and only where Android runs apps on other displays: some phones
        // (Android Go ones among them) leave that out and open the app on the
        // phone's own screen instead (#635).
        (if (elevated.appWindows) {
            // Sized by the PC's display scaling: real pixels and the dpi to draw at (#1590).
            listOf(CapabilityIds.MIRROR_VIRTUAL_DISPLAY, CapabilityIds.MIRROR_RESIZE_DPI) +
                (if (elevated.appProfiles) listOf(CapabilityIds.MIRROR_APP_PROFILES) else emptyList()) +
                // Goes on with what an app has open on the phone, and gives it back.
                (if (elevated.appContinue) listOf(CapabilityIds.MIRROR_APP_CONTINUE) else emptyList()) +
                // The phone's own desktop (DeX, Android's desktop mode), where it says it has one.
                (if (elevated.desktop) listOf(CapabilityIds.MIRROR_DESKTOP) else emptyList()) +
                // A clicked notification's own screen in its app's window (#879): from
                // Android 12, which says whether its intent starts an activity.
                (if (build.sdk >= Build.VERSION_CODES.S) listOf(CapabilityIds.MIRROR_NOTIFICATION_LINK) else emptyList())
        } else {
            emptyList()
        }) +
        // A PC can uninstall an app through Elevated (D349); in the Play build, through
        // Android's own dialog on the phone, once its apps may go to PCs at all.
        (if (if (build.play) {
                phone.sharesAppList
            } else {
                // Only through the helper, which removes the main user's app and no copy of it.
                // The system service's own call doesn't say whose app it removes.
                elevated.appManage
            }
        ) {
            // The Play build also says the phone asks first, so a PC says to look there.
            if (build.play) listOf(CapabilityIds.MIRROR_APPS_UNINSTALL, CapabilityIds.MIRROR_APPS_UNINSTALL_ASK) else listOf(CapabilityIds.MIRROR_APPS_UNINSTALL)
        } else {
            emptyList()
        }) +
        // ...and look after its apps through the shell helper (#762); the
        // system service has no calls for it.
        // With every app listed for System apps, to remove and restore (#762).
        (if (elevated.appManage) listOf(CapabilityIds.MIRROR_APPS_MANAGE, CapabilityIds.MIRROR_APPS_ALL) else emptyList()) +
        // Sharper icons for the app list, which a PC gets from a phone with either.
        (if (elevated.appWindows || elevated.appManage) listOf(CapabilityIds.MIRROR_APPS_ICONS) else emptyList()) +
        // Several of the PC's fingers at once, for key mapping in games (#739).
        (if (elevated.multiTouch) listOf(CapabilityIds.MIRROR_TOUCH_MULTI) else emptyList()) +
        // The PC's mouse as a mouse in its mirror and app windows (#1856).
        (if (elevated.mouse) listOf(CapabilityIds.MIRROR_INPUT_MOUSE) else emptyList()) +
        // What a PC saw until the connection was lost goes on without a question (#1877).
        (if (elevated.screenMirror || elevated.appWindows) {
            listOf(CapabilityIds.MIRROR_RESUME)
        } else {
            emptyList()
        }) +
        // The PC's mouse over the edge of its screen, with a pointer of the phone's own (#107).
        (if (elevated.pointerFlow) {
            listOf(CapabilityIds.MIRROR_POINTER, CapabilityIds.MIRROR_POINTER_MOTION)
        } else {
            emptyList()
        }) +
        // ...at its bottom edge too, for a PC with this phone above it (#1450).
        (if (elevated.pointerAtAnyEdge) listOf(CapabilityIds.MIRROR_POINTER_EDGES) else emptyList()) +
        // Picking the phone up lights its screen, turned off while mirroring (#1424).
        (if (elevated.watchesPickup) listOf(CapabilityIds.MIRROR_SCREEN_PICKUP) else emptyList()) +
        // Asked for when a PC wants the sound, or streamed via Elevated helper.
        (if (build.sdk >= Build.VERSION_CODES.Q || elevated.deviceAudio) {
            listOf(CapabilityIds.MIRROR_AUDIO_PLAYBACK)
        } else {
            emptyList()
        }) +
        // The same sound on its own, without the screen.
        (if (build.sdk >= Build.VERSION_CODES.Q || elevated.deviceAudio) {
            listOf(CapabilityIds.MIRROR_SOUND, CapabilityIds.MIRROR_VOLUME)
        } else {
            emptyList()
        }) +
        (if (phone.decodesHevc) listOf(CapabilityIds.MIRROR_DECODE_HEVC) else emptyList()) +
        // What the phone runs on, and whether its system refuses Assist (#541):
        // a PC then shows the screen view-only and says why.
        phone.harmony
