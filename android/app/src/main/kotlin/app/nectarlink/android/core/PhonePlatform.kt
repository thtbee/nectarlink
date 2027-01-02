// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.unlock.LinuxUnlockKeys
import app.nectarlink.android.unlock.UnlockKeys
import app.nectarlink.android.unlock.UnlockPrompts
import app.nectarlink.core.AppIconKey
import app.nectarlink.core.LinuxUnlockAttempt
import app.nectarlink.core.UnlockRefusal
import android.app.Notification
import android.content.Context
import android.os.Build
import android.util.Log
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.camera.ContinuityCameraRequests
import app.nectarlink.android.clipboard.ClipboardSaver
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.mirror.AppWindowRequests
import app.nectarlink.android.mirror.PcInput
import app.nectarlink.android.notifications.NotificationActions
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.media.PhoneMedia
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.AppManage
import app.nectarlink.android.mirror.AppWindows
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.mirror.MirrorRequest
import app.nectarlink.android.mirror.MirrorRequests
import app.nectarlink.android.mirror.MirrorService
import app.nectarlink.android.mirror.PhoneScreenService
import app.nectarlink.android.mirror.PhoneScreenShare
import app.nectarlink.android.mirror.PcSoundVolume
import app.nectarlink.android.mirror.PcTyping
import app.nectarlink.android.mirror.LostViews
import app.nectarlink.android.mirror.ScreenYes
import app.nectarlink.android.mirror.ShareStops
import app.nectarlink.android.mirror.SoundFallback
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.sms.SmsNotificationMatch
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.android.webcam.WebcamRequest
import app.nectarlink.android.webcam.WebcamRequests
import app.nectarlink.android.webcam.WebcamService
import app.nectarlink.core.CallCommand
import app.nectarlink.core.CallLogEntry
import app.nectarlink.core.Contact
import app.nectarlink.core.SmsAttachment
import app.nectarlink.core.SmsMessage
import app.nectarlink.core.SmsPartData
import app.nectarlink.core.SmsPlace
import app.nectarlink.core.SmsResults
import app.nectarlink.core.SmsThread
import app.nectarlink.core.FileToSend
import app.nectarlink.core.MediaAction
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.MirrorOptions
import app.nectarlink.core.PhoneApp
import app.nectarlink.core.PhoneAppIcon
import app.nectarlink.core.PhoneToggleValue
import app.nectarlink.core.PhotoAlbum
import app.nectarlink.core.PhotoItem
import app.nectarlink.core.PhotoThumb
import app.nectarlink.core.NotificationFailure
import app.nectarlink.core.Platform
import app.nectarlink.core.PointerEntry
import app.nectarlink.core.PointerPosition
import app.nectarlink.core.PointerScreen
import app.nectarlink.core.StorageEntry
import app.nectarlink.core.StorageReadFile
import app.nectarlink.core.StorageSpace
import app.nectarlink.core.StorageWriteDone
import app.nectarlink.core.TaskNotify
import app.nectarlink.core.TouchPhase
import app.nectarlink.core.WebcamControlRequest
import app.nectarlink.core.WebcamControlsInfo
import app.nectarlink.core.WebcamOptions

/** How long the owner has to agree to enrolling, and to an unlock (inside the core's 90 s and 30 s). */
private const val ENROLL_WAIT_MS = 85_000L
private const val UNLOCK_WAIT_MS = 28_000L

/**
 * What the core asks of the phone: ring it, and act on its notifications
 * for a PC (dismiss, reply, run an action).
 */
internal class PhonePlatform(
    context: Context,
    private val ringer: Ringer,
    private val media: PhoneMedia,
    /** Shows a link a PC sent: (PC's ID, link) → shown. */
    private val onLink: (String, String) -> Boolean,
    /** Shows a PC's Play on phone offer: (PC's ID, player, title) → shown. */
    private val onWatch: (String, String, String?, app.nectarlink.core.WatchFileOffer?) -> Boolean,
    /** Asks the user to start the microphone for a PC: PC's ID → asked. */
    private val onMic: (String) -> Boolean,
    /** The PC stopped asking for (or listening to) the microphone: PC's ID. */
    private val onMicStop: (String) -> Unit,
    /** Shows or updates a watched task from a PC: (PC's ID, task) → shown. */
    private val onTask: (String, TaskNotify) -> Boolean,
    /** The phone's calls (created after this). */
    private val calls: () -> PhoneCalls,
    /** Calls in other apps, from their notifications (created after this). */
    private val appCalls: () -> app.nectarlink.android.calls.AppCalls,
    /** The phone's contacts (created after this). */
    private val contacts: () -> PhoneContacts,
    /** The phone's texts (created after this). */
    private val sms: () -> PhoneSms,
    /** The phone's quick settings (created after this). */
    private val toggles: () -> PhoneToggles,
    /** The phone's shared storage (created after this). */
    private val storage: () -> PhoneStorage,
    /** Asks the user to share the screen with a PC: (PC's ID, request) → asked. */
    private val onMirror: (String, MirrorRequest) -> Boolean,
    /** Asks the user to stream the camera as a webcam to a PC: (PC's ID, request) → asked. */
    private val onWebcam: (String, WebcamRequest) -> Boolean,
    /** Apps in windows of their own on PCs (Elevated). */
    private val appWindows: AppWindows,
    /** Resolves a paired PC's display name by ID. */
    private val nameOf: (String) -> String = { "" },
    private val modelOf: (String) -> String? = { null },
    /** Notifies when a PC starts or stops typing on this phone without mirroring. */
    private val onKeyboardFromPc: (String, Boolean) -> Unit = { _, _ -> },
    /** A PC ended session 0, which this phone's view of its screen is too. */
    private val onPcScreenStopped: (String) -> Unit = {},
    /** Whether "Typing from" a PC shows now. */
    private val typingFrom: (String) -> Boolean = { false },
    /** Tells a PC that wants to type here that this phone asks first. */
    private val onKeyboardRefused: (String) -> Unit = {},
    /** Tells a PC that the app window it waits for won't open, and why if that helps. */
    private val onAppWindowRefused: (String, UInt, ULong?, AppWindowRequests.Unasked?) -> Unit = { _, _, _, _ -> },
    /** Notifies when a clip from a paired device was written to this phone's clipboard (#1315). */
    private val onClipboardSynced: () -> Unit = {},
    /** True while [Core.copyClipboardHistory] is re-copying an existing local history clip (#1361). */
    private val isLocalHistoryCopy: () -> Boolean = { false },
    /** Notifies when a text clip from a paired device arrived (clears any pending image prompt). */
    private val onClipboardTextReceived: () -> Unit = {},
    /** Notifies when an image clip from a paired device was cached and put on the clipboard (#1361). */
    private val onClipboardImageReceived: (fileName: String, mime: String) -> Unit = { _, _ -> },
    /** Tells a PC that Elevated's input was already refused for an app window (#1509). */
    private val onAppWindowInputBlocked: (String, UInt) -> Unit = { _, _ -> },
    /** Tells a PC that its Send was only an Enter, as Assist is off. */
    private val onSendNeedsAssist: (String, UInt) -> Unit = { _, _ -> },
    /** Tells a PC that its Enter left the text beside a Send button. */
    private val onEnterBySend: (String, UInt) -> Unit = { _, _ -> },
) : Platform {
    private val sendNeedsAssist = app.nectarlink.android.mirror.SendNeedsAssist()
    private val enterBySend = app.nectarlink.android.mirror.EnterBySend()
    private val context = context.applicationContext
    private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())

    init {
        PcInput.phone = this.context
    }

    override fun startRinging() = ringer.startRinging()

    override fun stopRinging() = ringer.stopRinging()

    override fun setClipboard(text: String): Boolean = PhoneClipboard.write(context, text).also {
        if (it) {
            PhoneClipboard.recordSyncedText(context, text, null)
            if (!isLocalHistoryCopy()) onClipboardTextReceived()
            onClipboardSynced()
        }
    }

    override fun setClipboardPrivate(text: String): Boolean = PhoneClipboard.writeSensitive(context, text).also {
        if (it) {
            PhoneClipboard.recordSyncedText(context, text, null)
            if (!isLocalHistoryCopy()) onClipboardTextReceived()
            onClipboardSynced()
        }
    }

    override fun clearClipboardPrivate(text: String) = PhoneClipboard.clearSensitive(context, text)

    override fun setClipboardRich(text: String, html: String?, rtf: String?): Boolean =
        PhoneClipboard.write(context, text, html).also {
            if (it) {
                PhoneClipboard.recordSyncedText(context, text, html)
                if (!isLocalHistoryCopy()) onClipboardTextReceived()
                onClipboardSynced()
            }
        }

    override fun setClipboardImage(mime: String, bytes: ByteArray): Boolean {
        val file = PhoneClipboard.writeImageFile(context, mime, bytes) ?: return false
        PhoneClipboard.recordSyncedNonText(context)
        if (!isLocalHistoryCopy()) {
            onClipboardImageReceived(file.name, ClipboardSaver.normalizeImageMime(mime, bytes))
        }
        onClipboardSynced()
        return true
    }

    override fun mediaCommand(player: String, action: MediaAction, position: ULong?) =
        media.command(player, action, position)

    override fun adbMayBeConnected(): Boolean = app.nectarlink.android.usb.AdbState.mayBeConnected(context)

    override fun openLink(fromId: String, url: String): Boolean = onLink(fromId, url)

    override fun watchOffered(
        fromId: String,
        player: String,
        title: String?,
        file: app.nectarlink.core.WatchFileOffer?,
    ): Boolean = onWatch(fromId, player, title, file)

    override fun taskNotify(fromId: String, task: TaskNotify): Boolean = onTask(fromId, task)

    override fun openPhoto(id: String, shows: List<String>): FileToSend? = RecentPhotos.open(context, id, shows)

    // Only an iPhone is asked for this: the JPEG made here to show a photo is smaller and
    // has lost its date and place, so one that's kept goes as it is.
    override fun openPhotoAsJpeg(id: String): FileToSend? = RecentPhotos.open(context, id)

    /** A motion photo's video is in the photo's own file. */
    override fun openLiveVideo(id: String): FileToSend? = null

    override fun openPhotoToRead(id: String): FileToSend? = RecentPhotos.open(context, id)

    /** Each read opens the content URI anew: nothing is kept for the next one. */
    override fun photoReadOver(id: String) = Unit

    /** Photos open from their content URIs, without a copy. */
    override fun photosOpenSlowly(): Boolean = false

    override fun photoFileDone(path: String) = Unit

    override fun photosLimited(): Boolean = RecentPhotos.hasPartialAccess(context)

    override fun openUri(uri: String): Int? = app.nectarlink.android.files.OutgoingFiles.openPersistedUri(context, uri)

    override fun photoAlbums(): List<PhotoAlbum> = RecentPhotos.albums(context)

    override fun photoList(album: String?, before: Long?, beforeId: String, limit: UInt): List<PhotoItem> =
        RecentPhotos.list(context, album, before, beforeId, limit.toInt())

    override fun photoDelete(ids: List<String>): UInt {
        // The Play build has no All files access: Android's own "Move to trash?" asks on
        // the phone, and the PC's list follows once the user says yes (none gone yet).
        if (BuildConfig.PLAY && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !PhoneStorage.hasAllFilesAccess(context)) {
            // Which PC asked doesn't come with it: "Your PC" (a sentence starts with it).
            val pc = context.getString(R.string.your_pc).replaceFirstChar { it.titlecase() }
            PhoneConfirm.trash(context, pc, RecentPhotos.contentUris(ids))
            return 0u
        }
        return RecentPhotos.moveToTrash(context, ids).toUInt()
    }

    override fun photoThumbs(ids: List<String>): List<PhotoThumb> = RecentPhotos.thumbs(context, ids)

    override fun endCallIfIdle(id: String): Boolean = calls().endCallIfIdle(id)

    override fun callCommand(id: String, command: CallCommand): Boolean =
        appCalls().command(id, command) ?: calls().command(id, command)

    override fun callLog(before: Long?, limit: UInt): List<CallLogEntry> =
        calls().callLog(before, limit.toInt())

    override fun callDial(number: String): Boolean = calls().dial(number)

    override fun callSims(): List<app.nectarlink.core.CallSim> = calls().sims()

    override fun callDialOn(number: String, sim: String): Boolean = calls().dialOn(number, sim)

    override fun diagFacts(): app.nectarlink.core.ReportDevice? =
        runCatching { app.nectarlink.android.diag.Reports.phone(context) }.getOrNull()

    override fun contacts(query: String?, offset: UInt, limit: UInt): List<Contact> =
        contacts().list(query, offset.toInt(), limit.toInt())

    /**
     * A PC asked to uninstall [pkg] (D349): through the Elevated helper, never NectarLink
     * itself, and for the main user only, so a clone or work copy of the app stays with its
     * data. Not one that came with the phone: that's Remove on the PC. True once Android said it's done.
     */
    override fun appUninstallRequested(pcId: String, pkg: String): Boolean {
        if (!AppManage.canUninstall(context, pkg)) return false
        if (BuildConfig.PLAY) return uninstallWithDialog(pcId, pkg)
        if (!AppManage.isOn(context, pcId) || !Elevated.supportsAppManage) return false
        // Null too for an app NectarLink can't see (one without an icon): the helper's answer counts then.
        val info = runCatching { context.packageManager.getApplicationInfo(pkg, 0) }.getOrNull()
        if (info != null && info.flags and android.content.pm.ApplicationInfo.FLAG_SYSTEM != 0) return false
        val remove = app.nectarlink.services.client.NectarlinkServiceContract.APP_REMOVE
        return AppManage.run(context, pcId, pkg, remove) == app.nectarlink.core.AppManageResult.DONE
    }

    /**
     * The Google Play build's uninstall: Android's own dialog on the phone, with or
     * without Elevated (never `pm uninstall`). True once the user said yes and the app
     * is gone, within the time the PC waits for an answer.
     */
    private fun uninstallWithDialog(pcId: String, pkg: String): Boolean {
        val info = runCatching { context.packageManager.getApplicationInfo(pkg, 0) }.getOrNull() ?: return false
        val label = runCatching { context.packageManager.getApplicationLabel(info).toString() }.getOrDefault(pkg)
        val pc = nameOf(pcId).ifEmpty { context.getString(R.string.your_pc).replaceFirstChar { it.titlecase() } }
        // The PC waits 20 s for the answer (node/api/media_stream.rs uninstall_phone_app); the ask lasts as long.
        PhoneConfirm.uninstall(context, pc, pkg, label, waitMs = UNINSTALL_WAITS * 250L)
        repeat(UNINSTALL_WAITS) {
            Thread.sleep(250)
            val installed = runCatching { context.packageManager.getPackageInfo(pkg, 0) }.isSuccess
            if (!installed) {
                PhoneConfirm.uninstalled(context, pkg)
                return true
            }
        }
        // The PC is told it wasn't uninstalled: the phone no longer offers it.
        PhoneConfirm.gaveUp(context, pkg)
        return false
    }

    /**
     * A PC asked to do [action] to [pkg] (#762): through the Elevated helper,
     * after the per-PC switch and the apps the phone protects ([AppManage]).
     */
    override fun appManageRequested(pcId: String, pkg: String, action: String): app.nectarlink.core.AppManageResult =
        AppManage.run(context, pcId, pkg, action)

    override fun mirrorRequested(pcId: String, options: MirrorOptions): Boolean =
        if (options.noPrompt && !options.soundOnly) {
            comesBack(pcId, options)
        } else if (options.app != null) {
            openAppWindow(pcId, options)
        } else {
            // Kept within what the encoder can take: a zero or huge value from
            // the PC would only make this mirroring fail to start.
            val request = MirrorRequest(
                pcId,
                options.maxSize.coerceIn(320u, 4096u).toInt(),
                options.fps.coerceIn(1u, 120u).toInt(),
                options.bitrate.coerceIn(500_000u, 50_000_000u).toInt(),
                options.audio,
                options.stayAwake,
                options.screenOff,
                options.soundOnly,
                noPrompt = options.soundOnly && options.noPrompt,
                run = options.run,
            )
            // Elevated shares at once, unless this PC has to ask each time. The stops are read first ([ShareStops]).
            val stops = ShareStops.count(pcId, ScreenYes.Sight.SCREEN)
            val ask = app.nectarlink.android.mirror.MirrorAsk.mustAsk(context, pcId)
            val elevated = Elevated.running && !ask
            // The sound alone, once the helper couldn't record it (#1061).
            val sound = if (request.soundOnly && elevated) {
                SoundFallback.start(request.noPrompt, Elevated.helperGeneration)
            } else {
                SoundFallback.Start.Helper
            }
            when {
                sound == SoundFallback.Start.Refuse -> false
                sound == SoundFallback.Start.Helper && elevated && MirrorService.startElevated(context, request, stops) -> true
                // App windows go without their sound rather than ask for it.
                request.noPrompt -> false
                else -> {
                    if (sound == SoundFallback.Start.Prompt) SoundFallback.prompted(Elevated.helperGeneration)
                    onMirror(pcId, request)
                }
            }
        }

    /**
     * [pcId] is back after a lost connection and asks by itself for what it saw until then
     * (#1877): it gets that without a question, or a no ([LostViews]).
     */
    private fun comesBack(pcId: String, options: MirrorOptions): Boolean {
        val app = options.app
        val view = if (app == null) LostViews.SCREEN else LostViews.View(options.session, app, options.appUser?.toInt() ?: 0)
        // The stops are read first ([ShareStops]).
        val stops = ShareStops.count(pcId, view.sight)
        val open = if (app == null) MirrorService.sharesScreenWith(pcId) else appWindows.shows(pcId, view)
        if (!LostViews.comesBack(context, pcId, view, open)) return false
        // An app that somebody has in front on the phone by now stays with them.
        if (app != null) return appWindows.open(pcId, options, stops, unlessInFront = !PhoneScreenShare.locked(context))
        val request = MirrorRequest(
            pcId,
            options.maxSize.coerceIn(320u, 4096u).toInt(),
            options.fps.coerceIn(1u, 120u).toInt(),
            options.bitrate.coerceIn(500_000u, 50_000_000u).toInt(),
            options.audio,
            options.stayAwake,
            options.screenOff,
            noPrompt = true,
            run = options.run,
        )
        return Elevated.running && MirrorService.startElevated(context, request, stops)
    }

    /** An app in a window on [pcId]: at once, or after a tap when this PC has to ask for the screen. */
    private fun openAppWindow(pcId: String, options: MirrorOptions): Boolean {
        val stops = ShareStops.count(pcId, ScreenYes.Sight.APP_WINDOWS)
        val ask = app.nectarlink.android.mirror.MirrorAsk.mustAsk(context, pcId) &&
            !MirrorService.sharesScreenWith(pcId) && !appWindows.hasOpen(pcId)
        if (!ask) return appWindows.open(pcId, options, stops)
        val pkg = options.app
        if (pkg == null || !appWindows.mayOpen(options)) return false
        val label = if (pkg == app.nectarlink.android.elevated.DesktopMode.APP) {
            context.getString(R.string.app_window_ask_desktop)
        } else {
            runCatching {
                val manager = context.packageManager
                manager.getApplicationLabel(manager.getApplicationInfo(pkg, 0)).toString()
            }.getOrDefault(pkg)
        }
        // The PC waits for a picture: it's told when there won't be one, and why.
        val refused = { why: AppWindowRequests.Unasked? -> onAppWindowRefused(pcId, options.session, options.run, why) }
        AppWindowRequests.ask(context, pcId, options.session, nameOf(pcId), label, refused, options.run) { stopsThen ->
            if (!appWindows.open(pcId, options, stopsThen)) refused(null)
        }
        return true
    }

    // ---- This phone's screen on another phone or tablet (#1775) ----

    override fun phoneScreenLook(): app.nectarlink.core.PhoneScreenLook = PhoneScreenShare.look(context)

    override fun phoneScreenAsked(peerId: String, question: app.nectarlink.core.PhoneScreenQuestion): app.nectarlink.core.PhoneScreenAsk =
        PhoneScreenShare.ask(
            context,
            peerId,
            nameOf(peerId),
            question,
            // Only where this phone knows what's in front, to keep it off Android's own questions:
            // through Assist, or the helper. The system service alone doesn't say.
            canUse = InputService.running || Elevated.supportsMultiTouch,
            model = modelOf(peerId),
        )

    override fun phoneScreenOver(peerId: String, ask: ULong, why: app.nectarlink.core.PhoneScreenEnd) =
        PhoneScreenShare.over(context, ask.toLong())

    // Real events when Elevated runs, gestures through Assist otherwise: they only do the touching.
    override fun phoneScreenInput(peerId: String, input: MirrorInputEvent) {
        if (!PcInput.takesFromViewer(context, peerId, input)) return
        // Who hears it when the phone refuses the helper's taps ([Core.onElevatedInputBlocked]).
        lastMirrorInput = peerId to SCREEN
        typeOrTouch(input, viewer = true)
    }

    /**
     * The phone's screen was lit on the phone (#1424): the mirror and app
     * windows of [only] (every PC when null) stop turning it off, for the rest
     * of their mirroring, until their PC asks again. The PCs it was off for.
     */
    fun screenLitHere(only: String?): Set<String> =
        setOfNotNull(MirrorService.screenLitHere(only)) + appWindows.screenLitHere(only)

    override fun mirrorPowerRequested(pcId: String, stayAwake: Boolean, screenOff: Boolean) {
        MirrorService.setPower(pcId, stayAwake, screenOff)
        appWindows.setPower(pcId, stayAwake, screenOff)
    }

    override fun mirrorSoundRequested(pcId: String, on: Boolean) = MirrorService.setSound(pcId, on)

    override fun mirrorVolumeChanged(pcId: String, level: UByte) = PcSoundVolume.fromPc(context, pcId, level.toInt())

    override fun mirrorRotateRequested(pcId: String, landscape: Boolean) = MirrorService.rotate(pcId, landscape)

    override fun mirrorStopRequested(pcId: String, session: UInt) {
        // No more typing from that PC: a password it typed isn't kept.
        InputService.forgetTyping()
        // Nor fingers it held down for a game (#739), should the link have dropped mid-press.
        if (session != SCREEN) {
            Elevated.forgetBlockedWindow(pcId, session)
            AppWindowRequests.forget(context, pcId, session)
            appWindows.displayOf(pcId, session)?.let { Elevated.liftFingers(it) }
            return appWindows.close(pcId, session)
        }
        onPcScreenStopped(pcId)
        PcInput.liftFingers()
        // Its typing ends with the screen, if it's shown that (MirrorService). This stop can also be
        // for the phone's sound alone, and the PC types on then.
        if (!MirrorRequests.isLateStop(pcId)) MirrorRequests.dismiss(context, pcId)
        MirrorService.stop(pcId)
    }

    /**
     * A stop that says which one it's for, by its number ([app.nectarlink.android.mirror.endedBy]).
     * What's newer goes on, and so does what goes the other way.
     */
    override fun mirrorRunStopped(pcId: String, session: UInt, run: ULong, askedHere: Boolean) {
        // The PC's screen, webcam or player isn't shown here any more. What it sees of this phone is.
        if (askedHere) return onPcScreenStopped(pcId)
        if (session != SCREEN) {
            AppWindowRequests.forget(context, pcId, session, run)
            // A late stop: the window has started over since, and its typing and fingers are its own.
            if (appWindows.outlives(pcId, session, run)) return
            InputService.forgetTyping()
            Elevated.forgetBlockedWindow(pcId, session)
            appWindows.displayOf(pcId, session)?.let { Elevated.liftFingers(it) }
            return appWindows.close(pcId, session, run)
        }
        if (!MirrorService.outlives(pcId, run)) {
            InputService.forgetTyping()
            PcInput.liftFingers()
        }
        MirrorRequests.stopped(context, pcId, run)
        MirrorService.stop(pcId, run)
    }

    /** That PC may not see this phone now: a desktop that runs on for it ends, and nothing comes back by itself. */
    override fun mirrorForbidden(pcId: String) = ShareStops.stopAll(pcId)

    override fun mirrorKeyframeRequested(pcId: String, session: UInt) =
        if (session == SCREEN) {
            MirrorService.keyframe(pcId)
            PhoneScreenService.keyframe(pcId)
        } else {
            appWindows.keyframe(pcId, session)
        }

    override fun mirrorOpenNotification(pcId: String, session: UInt, key: String) {
        appWindows.openNotification(pcId, session, key)
    }

    override fun mirrorResizeRequested(pcId: String, session: UInt, width: UInt, height: UInt, zoom: UInt, dpi: UInt?) {
        if (session != SCREEN) appWindows.resize(pcId, session, width.toInt(), height.toInt(), zoom.toInt(), dpi?.toInt())
    }

    // The PC's mouse over the edge of its screen (#107): a pointer of the
    // phone's own, moved by a virtual mouse the Elevated helper adds.
    override fun pointerEnter(pcId: String, edge: String, y: Float): PointerEntry {
        if (app.nectarlink.android.elevated.FacingEdge.parse(edge) == null) return PointerEntry.Unable
        // Asked each time for the screen, the phone doesn't hand it over to a mouse unasked.
        if (!PcInput.mayControl(context, pcId)) return PointerEntry.AsksFirst
        val asked = android.os.SystemClock.elapsedRealtime()
        val info = Elevated.pointerStart(edge, y) ?: return PointerEntry.Unable
        Log.i(TAG, "the pointer for the PC's mouse took ${android.os.SystemClock.elapsedRealtime() - asked} ms")
        PcInput.pointerEntered(context, pcId)
        // Its keys type on the phone now: with Assist on demand, Assist comes
        // on for them, to hide the phone's keyboard as they type (#892, #921).
        app.nectarlink.android.banking.AssistOnDemand.pointer(context, pcId, true)
        // Before its first click: one into a text field would show the keyboard for a moment (#1796).
        app.nectarlink.android.mirror.SoftKeyboardHider.onPointerEntered(pcId)
        return PointerEntry.Entered(PointerScreen(info.width.toUInt(), info.height.toUInt(), info.scale))
    }

    override fun pointerMove(pcId: String, dx: Int, dy: Int, buttons: UByte, wheel: Byte) {
        // The screen isn't shared with that PC any more, and it has to ask.
        if (!PcInput.mayControl(context, pcId)) return PcInput.sharingEnded(context, pcId)
        val arrived = Elevated.pointerMove(dx, dy, PcInput.buttons(context, pcId, buttons.toInt()), wheel.toInt())
        app.nectarlink.android.mirror.SoftKeyboardHider.onPointerMoved(pcId, arrived)
    }

    override fun pointerWhere(pcId: String): PointerPosition? =
        Elevated.pointerWhere()?.let { (x, y) -> PointerPosition(x, y) }

    override fun pointerLeave(pcId: String) {
        val othersMouse = PcInput.pointerFromAnother(pcId)
        // A PC lost while it dragged with a finger never lifts it.
        if (PcInput.pointerLeft(pcId)) PcInput.liftFingers()
        app.nectarlink.android.mirror.SoftKeyboardHider.onSessionEnded(pcId)
        app.nectarlink.android.banking.AssistOnDemand.pointer(context, pcId, false)
        // Also for a PC lost before its mouse was noted here, but never another PC's.
        if (!othersMouse) PcInput.stopPointer()
    }

    // Another phone using this tablet as its touchpad and keyboard target (#651);
    // the core lets in only a device this one allowed.
    override fun deviceInput(peer: String, input: app.nectarlink.core.DeviceInput): Boolean {
        // Its click isn't this device's owner answering one of NectarLink's questions.
        if (input !is app.nectarlink.core.DeviceInput.Move && input !is app.nectarlink.core.DeviceInput.Scroll) PcInput.tappedFromTouchpad(peer)
        return app.nectarlink.android.elevated.DeviceControl.handle(context, input)
    }

    // Real events when Elevated runs; gestures through the accessibility service otherwise.
    override fun mirrorInput(pcId: String, session: UInt, requested: MirrorInputEvent) {
        if (session == SCREEN && !PcInput.takes(context, pcId, requested, typing = typingFrom(pcId))) return
        lastMirrorInput = pcId to session
        // Hide the phone's on-screen keyboard while a PC types on its screen (#921).
        if (session == SCREEN) {
            when (requested) {
                is MirrorInputEvent.Text -> app.nectarlink.android.mirror.SoftKeyboardHider.onTypingInput(pcId)
                is MirrorInputEvent.Key -> when {
                    requested.key == "lock" -> app.nectarlink.android.mirror.SoftKeyboardHider.onReset()
                    app.nectarlink.android.mirror.SoftKeyboardState.isTypingKey(requested.key) ->
                        app.nectarlink.android.mirror.SoftKeyboardHider.onTypingInput(pcId)
                }
                else -> {}
            }
        }
        // Send needs the accessibility service. Without it, it's a plain Enter.
        var input = requested
        if (requested is MirrorInputEvent.Key && requested.key == "send") {
            // An app window's box is on that window's display, not the screen's (#220).
            val display = if (session == SCREEN) null else appWindows.displayOf(pcId, session)
            val enter = MirrorInputEvent.Key("enter")
            if (session == SCREEN || display != null) {
                val queued = InputService.pressSend(display) {
                    if (session == SCREEN) {
                        Elevated.takesInput(InputService.running) && Elevated.handle(enter)
                    } else {
                        appWindows.input(pcId, session, enter)
                        true
                    }
                }
                if (queued) return
            }
            val assistComes = app.nectarlink.android.banking.AssistOnDemand.isEnabled(context)
            val now = android.os.SystemClock.elapsedRealtime()
            if (sendNeedsAssist.tell(pcId, session, InputService.running, assistComes, now)) onSendNeedsAssist(pcId, session)
            input = enter
        } else if (requested is MirrorInputEvent.Key && requested.key == "enter") {
            lookForSend(pcId, session)
        }
        if (session != SCREEN) {
            if (Elevated.shouldNotifyBlockedAppWindow(pcId, session)) {
                onAppWindowInputBlocked(pcId, session)
            }
            InputService.behindEdits { appWindows.input(pcId, session, input) }
            return
        }
        if (input is MirrorInputEvent.Key) {
            when (input.key) {
                "keyboard_on" -> {
                    if (PcInput.mayControl(context, pcId)) onKeyboardFromPc(pcId, true) else onKeyboardRefused(pcId)
                    return
                }
                "keyboard_off" -> {
                    onKeyboardFromPc(pcId, false)
                    InputService.forgetTyping()
                    return
                }
            }
        }
        typeOrTouch(input)
    }

    /** Text by Assist where it writes it better, everything else in order after it. */
    private fun typeOrTouch(input: MirrorInputEvent, viewer: Boolean = false) {
        if (input is MirrorInputEvent.Text && PcTyping.assistFirst(input.text, InputService.running)) {
            // A word from the PC's input method, an emoji, an accented letter: Assist writes it
            // into the field. Where it can't, the helper pastes it, as with Assist off (#1249), or
            // Assist pastes it when the phone refuses the helper's input (#1509).
            val typed: MirrorInputEvent.Text = input
            InputService.typeOr(typed.text) { Elevated.takesInput(InputService.running) && Elevated.handle(typed, viewer) }
            return
        }
        InputService.behindEdits { screenInput(input, viewer) }
    }

    /**
     * The PC pressed a plain Enter: if its text then still stands beside a Send button, that
     * PC may ask whether Enter should send. Only Assist can see one; without it nobody asks.
     */
    private fun lookForSend(pcId: String, session: UInt) {
        if (!InputService.running) return
        val display = if (session == SCREEN) null else appWindows.displayOf(pcId, session) ?: return
        if (!enterBySend.look(pcId, session, android.os.SystemClock.elapsedRealtime())) return
        InputService.afterEnter(display) {
            enterBySend.told(pcId, session, android.os.SystemClock.elapsedRealtime())
            onEnterBySend(pcId, session)
        }
    }

    /** The PC's input on the phone's screen, or a [viewer]'s, by the helper or Assist. */
    private fun screenInput(input: MirrorInputEvent, viewer: Boolean) {
        if (viewer && !InputService.running && !Elevated.supportsMultiTouch) return
        // A phone that refuses the helper's taps (Xiaomi without USB debugging (Security
        // settings), #1288) gets them through Assist when it's on.
        if (!Elevated.takesInput(InputService.running) || !Elevated.handle(input, viewer)) {
            // Assist plays one finger's finished gesture: another finger (#739) would
            // only spoil it, and the PC sends them only while the helper runs.
            if (input is MirrorInputEvent.Touch && input.pointer.toInt() != 0) return
            InputService.handle(input)
        } else if (input is MirrorInputEvent.Key || input is MirrorInputEvent.Text ||
            (input is MirrorInputEvent.Touch && input.action == TouchPhase.DOWN) ||
            (input is MirrorInputEvent.Mouse && input.buttons.toInt() != 0)
        ) {
            // Text the helper types never reaches Assist's typing cache, which
            // would otherwise write over it with the next accented letter.
            InputService.forgetTyping()
        }
    }

    override fun webcamRequested(pcId: String, options: WebcamOptions): Boolean {
        val request = WebcamRequest(
            pcId = pcId,
            width = options.width.toInt(),
            height = options.height.toInt(),
            fps = options.fps.toInt(),
            bitrate = options.bitrate.toInt(),
            camera = options.camera,
        )
        return onWebcam(pcId, request)
    }

    override fun micRequested(pcId: String): Boolean = onMic(pcId)

    /** Asks "Allow once?" while this phone can't tell if it's near the PC (#862); blocks until answered. */
    override fun proximityAllowOnce(pcId: String, pcName: String, what: String): Boolean =
        app.nectarlink.android.proximity.ProximityPrompts.ask(context, pcId, nameOf(pcId).ifBlank { pcName }, what)

    // ---- Unlock the PC with this phone (ADR 0009) ----

    override fun unlockWrap(pc: String, pcName: String, userName: String, user: String, key: ByteArray): ByteArray {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || !UnlockKeys.supported(context)) {
            throw UnlockRefusal.Unsupported()
        }
        val made = runCatching { UnlockKeys.newWrapCipher(context, pc, user) }.getOrElse {
            // Not "turn it on": it's on, and this phone's key storage said no.
            android.util.Log.w("NectarLinkUnlock", "no unlock key", it)
            UnlockPrompts.keyRefused(context, pcName)
            throw UnlockRefusal.Unsupported()
        }
        val authorized = try {
            UnlockPrompts.ask(context, pcName, userName, enroll = true, made.cipher, ENROLL_WAIT_MS)
        } catch (refusal: UnlockRefusal) {
            UnlockKeys.discard(made)
            throw refusal
        }
        return runCatching { UnlockKeys.wrapped(authorized, authorized.doFinal(key)) }
            .onSuccess { UnlockKeys.confirm(context, made) }
            .getOrElse {
                UnlockKeys.discard(made)
                throw UnlockRefusal.Declined()
            }
    }

    override fun unlockUnwrap(pc: String, pcName: String, userName: String, user: String, wrapped: ByteArray): ByteArray {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) throw UnlockRefusal.Unsupported()
        val cipher = try {
            UnlockKeys.unwrapCipher(context, pc, user, wrapped)
        } catch (_: UnlockKeys.KeyGone) {
            throw UnlockRefusal.KeyGone()
        }
        // Declined, or Dismissed when the prompt closed without an answer (#929).
        val authorized = UnlockPrompts.ask(context, pcName, userName, enroll = false, cipher, UNLOCK_WAIT_MS)
        // A key that doesn't decrypt it (a changed copy on the PC) gives nothing back.
        return runCatching { authorized.doFinal(UnlockKeys.ciphertext(wrapped)) }
            .getOrElse {
                UnlockKeys.unwrapFailed(context, pc, user, it)
                throw UnlockRefusal.KeyGone()
            }
    }

    override fun unlockForget(pc: String, user: String?) = UnlockKeys.forget(context, pc, user)

    override fun linuxUnlockEnroll(
        pc: String,
        pcName: String,
        userName: String,
        uid: UInt,
        timeoutMs: ULong,
        attempt: LinuxUnlockAttempt,
    ): ByteArray {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || !UnlockKeys.supported(context)) {
            throw UnlockRefusal.Unsupported()
        }
        val waitMs = timeoutMs.coerceAtMost(ENROLL_WAIT_MS.toULong()).toLong()
        return LinuxUnlockKeys.enroll(context, pc, pcName, userName, uid, waitMs, attempt)
    }

    override fun linuxUnlockSign(pc: String, uid: UInt, transcript: ByteArray, attempt: LinuxUnlockAttempt): ByteArray {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) throw UnlockRefusal.Unsupported()
        return LinuxUnlockKeys.sign(context, pc, uid, transcript, UNLOCK_WAIT_MS, attempt)
    }

    override fun linuxUnlockForget(pc: String, uid: UInt?) = LinuxUnlockKeys.forget(context, pc, uid)

    override fun micStopRequested(pcId: String) {
        onMicStop(pcId)
        app.nectarlink.android.mic.MicService.stop(context, pcId)
    }

    override fun callAudioRequested(pcId: String, callId: String): Boolean =
        app.nectarlink.android.calls.CallAudioService.start(context, pcId)

    override fun callAudioApps(pcId: String): List<app.nectarlink.core.VoiceChatApp> {
        val packages = context.packageManager
        return app.nectarlink.android.calls.VoiceChatRules.chats(
            app.nectarlink.android.elevated.Elevated.voiceChatUids().orEmpty(),
            packagesOf = { packages.getPackagesForUid(it)?.toList().orEmpty() },
            nameOf = { pkg ->
                runCatching { packages.getApplicationInfo(pkg, 0).loadLabel(packages).toString() }.getOrDefault(pkg)
            },
            own = context.packageName,
        ).map { app.nectarlink.core.VoiceChatApp(it.pkg, it.name) }
    }

    override fun callAudioAppRequested(pcId: String, pkg: String?, callId: String?): Boolean =
        app.nectarlink.android.calls.CallAudioService.startApp(context, pcId, pkg, callId)

    override fun callAudioStopRequested(pcId: String) =
        app.nectarlink.android.calls.CallAudioService.stop(pcId)

    override fun webcamStopRequested(pcId: String) {
        WebcamRequests.dismiss(context, pcId)
        WebcamService.stopForPc(context, pcId)
    }

    override fun webcamKeyframeRequested(pcId: String) =
        WebcamService.keyframe(pcId)

    override fun webcamControlRequested(pcId: String, control: WebcamControlRequest): WebcamControlsInfo =
        WebcamService.control(pcId, control)

    override fun cameraCaptureRequested(pcId: String, requestId: String, mode: String): Boolean {
        // In the background with notifications off, the camera screen can't be shown or
        // offered: say no now rather than let the PC wait out its request.
        val inFront = androidx.lifecycle.ProcessLifecycleOwner.get().lifecycle.currentState
            .isAtLeast(androidx.lifecycle.Lifecycle.State.STARTED)
        val canNotify = androidx.core.content.ContextCompat.checkSelfPermission(
            context,
            android.Manifest.permission.POST_NOTIFICATIONS,
        ) == android.content.pm.PackageManager.PERMISSION_GRANTED
        if (!inFront && !canNotify) return false
        // The camera screen is open for another PC: that one keeps it.
        if (ContinuityCameraRequests.busyFor(pcId)) return false
        val pcName = nameOf(pcId)
        mainHandler.post { ContinuityCameraRequests.show(context, pcId, requestId, mode, pcName) }
        return true
    }

    override fun cameraCaptureCancelled(pcId: String, requestId: String) {
        mainHandler.post { ContinuityCameraRequests.cancelFromPc(context, pcId, requestId) }
    }

    /** The apps a PC may show: on Play, only once the user allowed it (its disclosure). */
    override fun phoneApps(withOff: Boolean): List<PhoneApp> =
        if (app.nectarlink.android.ui.Disclosures.appsShared(context)) AppWindows.list(context, withOff) else emptyList()

    /** Sharper icons of those apps, under the same disclosure. */
    override fun phoneAppIcons(apps: List<AppIconKey>): List<PhoneAppIcon> =
        if (app.nectarlink.android.ui.Disclosures.appsShared(context)) AppWindows.icons(context, apps) else emptyList()

    /** Every app of the main user, for a PC's System apps (#762), through the Elevated helper. */
    override fun allPhoneApps(): List<PhoneApp> =
        if (app.nectarlink.android.ui.Disclosures.appsShared(context)) AppManage.allApps(context) else emptyList()

    override fun smsThreads(limit: UInt): List<SmsThread> = sms().threads(limit.toInt())

    override fun smsThreadsBefore(before: SmsPlace, limit: UInt): List<SmsThread> = sms().threadsBefore(before, limit.toInt())

    override fun smsThreadsWith(people: List<String>): List<SmsThread> = sms().threadsWith(people)

    override fun smsSearch(text: String, before: SmsPlace?, limit: UInt): SmsResults = sms().search(text, before, limit.toInt())

    override fun smsMessages(thread: String, before: Long?, limit: UInt): List<SmsMessage> =
        sms().messages(thread, before, limit.toInt())

    override fun smsSend(to: List<String>, body: String): Boolean = sms().send(to, body)

    override fun sendSmsWithAttachments(to: List<String>, body: String, attachments: List<SmsAttachment>): Boolean =
        sms().send(to, body, attachments)

    override fun smsSims(): List<app.nectarlink.core.CallSim> = sms().sims()

    override fun smsSendOn(to: List<String>, body: String, attachments: List<SmsAttachment>, sim: String): Boolean =
        sms().send(to, body, attachments, sim)

    override fun smsSendGroup(to: List<String>, body: String, attachments: List<SmsAttachment>, sim: String?): Boolean =
        sms().sendGroup(to, body, attachments, sim)

    /**
     * Marks a conversation read the way its messaging app does: by its notification's
     * "Mark as read" button, which updates the app's own state (writing the phone's messages
     * alone doesn't, and the notification stays) and takes the notification away. A notification
     * without one is dismissed. With Elevated, the messages are also marked in the phone's
     * database. True when any of it was done.
     */
    override fun smsMarkRead(thread: String): Boolean {
        val id = thread.toLongOrNull() ?: return false
        val inApp = markReadInApp(id)
        val inMessages = Elevated.markSmsRead(id)
        return inApp || inMessages
    }

    /**
     * Marks a conversation's latest received text (or the one [message] names) unread in the
     * phone's messages, through the Elevated helper. Messaging apps such as Google Messages keep
     * their own state besides, so their badge may not follow; the phone's messages do.
     */
    override fun smsMarkUnread(thread: String, message: String?): Boolean {
        val id = thread.toLongOrNull()?.takeIf { it > 0 && thread.all { c -> c in '0'..'9' } } ?: return false
        val (mms, number) = if (message != null) {
            PhoneSms.parseMessageId(message) ?: return false
        } else {
            sms().latestReceived(id) ?: return false
        }
        return Elevated.markSmsUnread(mms, number)
    }

    /**
     * Deletes a conversation ([messages] empty), or only those of its messages, from the phone's
     * messages, through the Elevated helper. The PC asked after its user chose to: not undoable.
     * [before] (ms) bounds a whole conversation to what the PC showed: a text dated after it,
     * which the user never saw, stays.
     */
    override fun smsDelete(thread: String, messages: List<String>, before: Long?): Boolean {
        val id = thread.toLongOrNull()?.takeIf { it > 0 && thread.all { c -> c in '0'..'9' } } ?: return false
        val ids = messages.map { PhoneSms.parseMessageId(it) ?: return false }
        return Elevated.deleteSms(id, ids, before)
    }

    private fun markReadInApp(thread: Long): Boolean {
        val listener = NotificationListener.instance ?: return false
        val people = sms().peopleOf(thread).ifEmpty { return false }
        // Only the texting app's own: a chat app's conversation with the same person isn't this one.
        val smsApp = android.provider.Telephony.Sms.getDefaultSmsPackage(context) ?: return false
        var done = false
        for (sbn in listener.active()) {
            if (sbn.packageName != smsApp) continue
            val n = sbn.notification ?: continue
            if (n.category != Notification.CATEGORY_MESSAGE) continue
            val title = (n.extras ?: continue).getCharSequence(Notification.EXTRA_TITLE)?.toString() ?: continue
            if (!SmsNotificationMatch.titleMatches(title, people)) continue
            val buttonIndex = n.actions.orEmpty().indexOfFirst { action ->
                action != null &&
                    action.actionIntent != null &&
                    !action.remoteInputs.orEmpty().any { it != null && it.allowFreeFormInput } &&
                    NotificationActions.isMarkAsRead(
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) action.semanticAction else 0,
                        action.title,
                    )
            }
            Log.i(TAG, "marking a conversation read ${if (buttonIndex >= 0) "with its button" else "by dismissing it"}")
            done = runCatching {
                if (buttonIndex >= 0) {
                    NotificationActions.run(context, listener, sbn.key, "$buttonIndex:read", null)
                } else {
                    listener.dismiss(sbn.key)
                }
            }.isSuccess || done
        }
        return done
    }

    override fun smsPart(id: String): SmsPartData? = sms().part(id)

    // A PC's backup of texts and calls (#755): reads only.
    override fun backupRows(set: app.nectarlink.core.BackupSet, after: Long, limit: UInt): app.nectarlink.core.BackupPage? =
        if (!StoreCapabilities.backup()) null else
            app.nectarlink.android.sms.PhoneBackup.rows(context, set, after, limit.toInt().coerceAtLeast(0))

    override fun backupPart(id: Long, offset: ULong, max: UInt): app.nectarlink.core.BackupPartChunk? =
        if (!StoreCapabilities.backup()) null else
            app.nectarlink.android.sms.PhoneBackup.part(context, id, offset.toLong(), max.toInt().coerceAtLeast(0))

    // A PC's backup of contacts (#1591): reads only.
    override fun backupContacts(after: Long, limit: UInt, seen: String?): app.nectarlink.core.BackupContactsPage? =
        if (!StoreCapabilities.backup()) null else
            app.nectarlink.android.contacts.PhoneContactsBackup.page(context, after, limit.toInt().coerceAtLeast(0), seen)

    override fun setPhoneToggle(id: String, value: PhoneToggleValue): Boolean =
        toggles().set(id, value)

    // A PC shows this phone's wallpaper on its Home (docs/protocol/wallpaper.md).
    override fun phoneWallpaper(): app.nectarlink.core.PhoneWallpaper =
        app.nectarlink.android.wallpaper.PhoneWallpaper.read(context)

    override fun storageList(path: String): List<StorageEntry> = storage().list(path)

    override fun storageId(path: String): String? = storage().idOf(path)

    override fun storageSpace(path: String): StorageSpace? = storage().spaceOf(path)

    override fun storageOpenRead(path: String): StorageReadFile = storage().openRead(path)

    override fun storageStagingDir(path: String): String? = storage().stagingDir(path)

    override fun storageWrite(path: String, stagedPath: String, modified: Long?): StorageWriteDone =
        storage().write(path, stagedPath, modified)

    override fun storageMkdir(path: String) = storage().mkdir(path)

    override fun storageRename(from: String, to: String, replace: Boolean) = storage().rename(from, to, replace)

    override fun storageDelete(path: String, confirmed: Boolean) = storage().delete(path, confirmed)

    override fun storageRemoveEmptyFolder(path: String) = storage().removeEmptyFolder(path)

    override fun storageThumb(path: String): ByteArray = storage().thumb(path)

    override fun dismissNotification(key: String) {
        val listener = NotificationListener.instance ?: throw NotificationFailure.Unsupported()
        if (NotificationActions.isOwn(context.packageName, key)) throw NotificationFailure.NotFound()
        listener.dismiss(key)
    }

    override fun runNotificationAction(key: String, action: String, reply: String?) {
        val listener = NotificationListener.instance ?: throw NotificationFailure.Unsupported()
        NotificationActions.run(context, listener, key, action, reply)
    }

    companion object {
        /** Which PC and mirroring sent the last taps and keys, for telling it they were refused. */
        @Volatile var lastMirrorInput: Pair<String, UInt>? = null

        private const val TAG = "PhonePlatform"

        /** Quarter seconds the Play build waits for the user's answer to Android's uninstall dialog: 18 s, under the PC's 20. */
        private const val UNINSTALL_WAITS = 72

        /** The phone's own screen's mirroring session. */
        internal const val SCREEN = 0u
    }
}
