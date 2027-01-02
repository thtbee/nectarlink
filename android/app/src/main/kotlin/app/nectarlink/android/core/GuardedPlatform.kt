// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import app.nectarlink.android.diag.Crashes
import app.nectarlink.core.AppIconKey
import app.nectarlink.core.CallCommand
import app.nectarlink.core.CallLogEntry
import app.nectarlink.core.CallSim
import app.nectarlink.core.Contact
import app.nectarlink.core.FileToSend
import app.nectarlink.core.LinuxUnlockAttempt
import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaFailure
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.MirrorOptions
import app.nectarlink.core.NotificationFailure
import app.nectarlink.core.PhoneApp
import app.nectarlink.core.PhoneAppIcon
import app.nectarlink.core.PhoneToggleValue
import app.nectarlink.core.Platform
import app.nectarlink.core.PhotoAlbum
import app.nectarlink.core.PhotoItem
import app.nectarlink.core.PhotoThumb
import app.nectarlink.core.PointerEntry
import app.nectarlink.core.PointerPosition
import app.nectarlink.core.ReadFailure
import app.nectarlink.core.ReportDevice
import app.nectarlink.core.SmsAttachment
import app.nectarlink.core.SmsMessage
import app.nectarlink.core.SmsPartData
import app.nectarlink.core.SmsPlace
import app.nectarlink.core.SmsResults
import app.nectarlink.core.SmsThread
import app.nectarlink.core.StorageEntry
import app.nectarlink.core.StorageFailure
import app.nectarlink.core.StorageReadFile
import app.nectarlink.core.StorageSpace
import app.nectarlink.core.StorageWriteDone
import app.nectarlink.core.TaskNotify
import app.nectarlink.core.UnlockRefusal
import app.nectarlink.core.WatchFileOffer
import app.nectarlink.core.WebcamControlFailure
import app.nectarlink.core.WebcamControlRequest
import app.nectarlink.core.WebcamControlsInfo
import app.nectarlink.core.WebcamOptions
import java.io.IOException

/**
 * The phone's [Platform] as the core calls it: an unexpected throwable in a
 * plain method would come back to the core as a panic (#597), so each one is
 * caught here, recorded with where it happened, and answered the way
 * "can't" is answered. Methods with a typed FFI error already have UniFFI
 * catch `Exception` into `Failed`, so wrapping them here records the crash
 * (excluding expected `IOException`s from storage) and returns a clean reason
 * without raw exception text.
 *
 * A `VirtualMachineError` (out of memory, mostly) isn't answered: it's
 * thrown on, since nothing after it can be trusted, but [onFatal] records
 * which method it came from first (#1054), since the core only sees that
 * a callback failed.
 */
internal class GuardedPlatform internal constructor(
    private val inner: Platform,
    private val onFatal: (String, VirtualMachineError) -> Unit = { _, _ -> },
    private val onError: (String, Throwable) -> Unit = { _, _ -> },
) : Platform {
    constructor(context: Context, inner: Platform) : this(
        inner = inner,
        onFatal = context.applicationContext.let { appContext ->
            { what, error -> Crashes.fatal(appContext, what, error) }
        },
        onError = context.applicationContext.let { appContext ->
            { what, error -> Crashes.caught(appContext, "Platform.$what", error) }
        },
    )

    /** Records [error] from [what] with [onFatal], which must not get in the way of throwing it on. */
    private fun fatal(what: String, error: VirtualMachineError): VirtualMachineError {
        try {
            onFatal(what, error)
        } catch (_: Throwable) {
            // The heap may be full: the error itself matters more.
        }
        return error
    }

    private inline fun <T> guard(what: String, fallback: T, block: () -> T): T =
        try {
            block()
        } catch (e: VirtualMachineError) {
            throw fatal(what, e)
        } catch (e: Throwable) {
            onError(what, e)
            fallback
        }

    private inline fun <T, E : Throwable> guardThrowing(
        what: String,
        isExpected: (Throwable) -> Boolean,
        shouldRecord: (Throwable) -> Boolean = { true },
        translate: (Throwable) -> E,
        block: () -> T,
    ): T =
        try {
            block()
        } catch (e: VirtualMachineError) {
            throw fatal(what, e)
        } catch (e: Throwable) {
            if (isExpected(e)) throw e
            if (shouldRecord(e)) onError(what, e)
            throw translate(e)
        }

    /** A list that can't be read is an error: an empty one would say there's nothing. */
    private inline fun <T> guardRead(what: String, block: () -> T): T = guardThrowing(
        what = what,
        isExpected = { it is ReadFailure },
        translate = { ReadFailure.Failed(it.javaClass.name) },
        block = block,
    )

    private inline fun <T> guardStorage(what: String, block: () -> T): T = guardThrowing(
        what = what,
        isExpected = { it is StorageFailure },
        shouldRecord = { it !is IOException },
        translate = { StorageFailure.Failed(it.javaClass.name) },
        block = block,
    )

    override fun startRinging() = guard("startRinging", Unit) { inner.startRinging() }

    override fun stopRinging() = guard("stopRinging", Unit) { inner.stopRinging() }

    override fun dismissNotification(key: String) = guardThrowing(
        "dismissNotification",
        isExpected = { it is NotificationFailure },
        translate = { NotificationFailure.Failed(it.javaClass.name) },
    ) {
        inner.dismissNotification(key)
    }

    override fun runNotificationAction(key: String, action: String, reply: String?) = guardThrowing(
        "runNotificationAction",
        isExpected = { it is NotificationFailure },
        translate = { NotificationFailure.Failed(it.javaClass.name) },
    ) {
        inner.runNotificationAction(key, action, reply)
    }

    override fun setClipboard(text: String): Boolean = guard("setClipboard", false) { inner.setClipboard(text) }

    override fun setClipboardRich(text: String, html: String?, rtf: String?): Boolean = guard("setClipboardRich", false) { inner.setClipboardRich(text, html, rtf) }

    override fun setClipboardPrivate(text: String): Boolean = guard("setClipboardPrivate", false) { inner.setClipboardPrivate(text) }

    override fun clearClipboardPrivate(text: String) = guard("clearClipboardPrivate", Unit) { inner.clearClipboardPrivate(text) }

    override fun setClipboardImage(mime: String, bytes: ByteArray): Boolean = guard("setClipboardImage", false) { inner.setClipboardImage(mime, bytes) }

    override fun mediaCommand(player: String, action: MediaAction, position: ULong?) = guardThrowing(
        "mediaCommand",
        isExpected = { it is MediaFailure },
        translate = { MediaFailure.Failed(it.javaClass.name) },
    ) {
        inner.mediaCommand(player, action, position)
    }

    override fun adbMayBeConnected(): Boolean = guard("adbMayBeConnected", false) { inner.adbMayBeConnected() }

    override fun openLink(fromId: String, url: String): Boolean = guard("openLink", false) { inner.openLink(fromId, url) }

    override fun watchOffered(fromId: String, player: String, title: String?, file: WatchFileOffer?): Boolean = guard("watchOffered", false) { inner.watchOffered(fromId, player, title, file) }

    override fun taskNotify(fromId: String, task: TaskNotify): Boolean = guard("taskNotify", false) { inner.taskNotify(fromId, task) }

    override fun openPhoto(id: String, shows: List<String>): FileToSend? =
        guard("openPhoto", null) { inner.openPhoto(id, shows) }

    override fun openPhotoAsJpeg(id: String): FileToSend? =
        guard("openPhotoAsJpeg", null) { inner.openPhotoAsJpeg(id) }

    override fun openLiveVideo(id: String): FileToSend? = guard("openLiveVideo", null) { inner.openLiveVideo(id) }

    override fun openPhotoToRead(id: String): FileToSend? = guardRead("openPhotoToRead") { inner.openPhotoToRead(id) }

    override fun photoReadOver(id: String) = guard("photoReadOver", Unit) { inner.photoReadOver(id) }

    override fun photosOpenSlowly(): Boolean = guard("photosOpenSlowly", false) { inner.photosOpenSlowly() }

    override fun photoFileDone(path: String) = guard("photoFileDone", Unit) { inner.photoFileDone(path) }

    override fun photosLimited(): Boolean = guard("photosLimited", false) { inner.photosLimited() }

    override fun openUri(uri: String): Int? =
        guard("openUri", null) { inner.openUri(uri) }

    override fun photoAlbums(): List<PhotoAlbum> = guardRead("photoAlbums") { inner.photoAlbums() }

    override fun photoList(album: String?, before: Long?, beforeId: String, limit: UInt): List<PhotoItem> = guardRead("photoList") { inner.photoList(album, before, beforeId, limit) }

    override fun photoThumbs(ids: List<String>): List<PhotoThumb> = guard("photoThumbs", emptyList()) { inner.photoThumbs(ids) }

    override fun photoDelete(ids: List<String>): UInt = guard("photoDelete", 0u) { inner.photoDelete(ids) }

    override fun endCallIfIdle(id: String): Boolean = guard("endCallIfIdle", false) { inner.endCallIfIdle(id) }
    override fun callCommand(id: String, command: CallCommand): Boolean = guard("callCommand", false) { inner.callCommand(id, command) }

    override fun callLog(before: Long?, limit: UInt): List<CallLogEntry> = guardRead("callLog") { inner.callLog(before, limit) }

    override fun callDial(number: String): Boolean = guard("callDial", false) { inner.callDial(number) }

    override fun callSims(): List<CallSim> = guard("callSims", emptyList()) { inner.callSims() }

    override fun callDialOn(number: String, sim: String): Boolean = guard("callDialOn", false) { inner.callDialOn(number, sim) }

    override fun contacts(query: String?, offset: UInt, limit: UInt): List<Contact> = guardRead("contacts") { inner.contacts(query, offset, limit) }

    override fun diagFacts(): ReportDevice? = guard("diagFacts", null) { inner.diagFacts() }

    override fun mirrorRequested(pcId: String, options: MirrorOptions): Boolean = guard("mirrorRequested", false) { inner.mirrorRequested(pcId, options) }

    override fun appUninstallRequested(pcId: String, pkg: String): Boolean = guard("appUninstallRequested", false) { inner.appUninstallRequested(pcId, pkg) }

    override fun appManageRequested(pcId: String, pkg: String, action: String): app.nectarlink.core.AppManageResult =
        guard("appManageRequested", app.nectarlink.core.AppManageResult.FAILED) { inner.appManageRequested(pcId, pkg, action) }

    // A phone that can't say counts as locked, and one that can't ask doesn't show anything.
    override fun phoneScreenLook(): app.nectarlink.core.PhoneScreenLook =
        guard("phoneScreenLook", app.nectarlink.core.PhoneScreenLook.LOCKED) { inner.phoneScreenLook() }

    override fun phoneScreenAsked(peerId: String, question: app.nectarlink.core.PhoneScreenQuestion): app.nectarlink.core.PhoneScreenAsk =
        guard("phoneScreenAsked", app.nectarlink.core.PhoneScreenAsk.CANT_ASK) { inner.phoneScreenAsked(peerId, question) }

    override fun phoneScreenOver(peerId: String, ask: ULong, why: app.nectarlink.core.PhoneScreenEnd) =
        guard("phoneScreenOver", Unit) { inner.phoneScreenOver(peerId, ask, why) }

    override fun phoneScreenInput(peerId: String, input: MirrorInputEvent) = guard("phoneScreenInput", Unit) { inner.phoneScreenInput(peerId, input) }

    override fun mirrorStopRequested(pcId: String, session: UInt) = guard("mirrorStopRequested", Unit) { inner.mirrorStopRequested(pcId, session) }

    override fun mirrorRunStopped(pcId: String, session: UInt, run: ULong, askedHere: Boolean) =
        guard("mirrorRunStopped", Unit) { inner.mirrorRunStopped(pcId, session, run, askedHere) }

    override fun mirrorForbidden(pcId: String) = guard("mirrorForbidden", Unit) { inner.mirrorForbidden(pcId) }

    override fun mirrorKeyframeRequested(pcId: String, session: UInt) = guard("mirrorKeyframeRequested", Unit) { inner.mirrorKeyframeRequested(pcId, session) }

    override fun mirrorOpenNotification(pcId: String, session: UInt, key: String) = guard("mirrorOpenNotification", Unit) { inner.mirrorOpenNotification(pcId, session, key) }

    override fun mirrorResizeRequested(pcId: String, session: UInt, width: UInt, height: UInt, zoom: UInt, dpi: UInt?) =
        guard("mirrorResizeRequested", Unit) { inner.mirrorResizeRequested(pcId, session, width, height, zoom, dpi) }

    override fun mirrorPowerRequested(pcId: String, stayAwake: Boolean, screenOff: Boolean) = guard("mirrorPowerRequested", Unit) { inner.mirrorPowerRequested(pcId, stayAwake, screenOff) }

    override fun mirrorRotateRequested(pcId: String, landscape: Boolean) = guard("mirrorRotateRequested", Unit) { inner.mirrorRotateRequested(pcId, landscape) }

    override fun mirrorSoundRequested(pcId: String, on: Boolean) = guard("mirrorSoundRequested", Unit) { inner.mirrorSoundRequested(pcId, on) }

    override fun mirrorVolumeChanged(pcId: String, level: UByte) = guard("mirrorVolumeChanged", Unit) { inner.mirrorVolumeChanged(pcId, level) }

    override fun mirrorInput(pcId: String, session: UInt, input: MirrorInputEvent) = guard("mirrorInput", Unit) { inner.mirrorInput(pcId, session, input) }

    override fun pointerEnter(pcId: String, edge: String, y: Float): PointerEntry = guard("pointerEnter", PointerEntry.Unable) { inner.pointerEnter(pcId, edge, y) }

    override fun pointerMove(pcId: String, dx: Int, dy: Int, buttons: UByte, wheel: Byte) = guard("pointerMove", Unit) { inner.pointerMove(pcId, dx, dy, buttons, wheel) }
    override fun deviceInput(peer: String, input: app.nectarlink.core.DeviceInput): Boolean = guard("deviceInput", false) { inner.deviceInput(peer, input) }

    override fun pointerWhere(pcId: String): PointerPosition? = guard("pointerWhere", null) { inner.pointerWhere(pcId) }

    override fun pointerLeave(pcId: String) = guard("pointerLeave", Unit) { inner.pointerLeave(pcId) }

    override fun webcamRequested(pcId: String, options: WebcamOptions): Boolean = guard("webcamRequested", false) { inner.webcamRequested(pcId, options) }

    override fun webcamStopRequested(pcId: String) = guard("webcamStopRequested", Unit) { inner.webcamStopRequested(pcId) }

    override fun micRequested(pcId: String): Boolean = guard("micRequested", false) { inner.micRequested(pcId) }

    override fun proximityAllowOnce(pcId: String, pcName: String, what: String): Boolean =
        guard("proximityAllowOnce", false) { inner.proximityAllowOnce(pcId, pcName, what) }

    override fun micStopRequested(pcId: String) = guard("micStopRequested", Unit) { inner.micStopRequested(pcId) }

    override fun callAudioRequested(pcId: String, callId: String): Boolean = guard("callAudioRequested", false) { inner.callAudioRequested(pcId, callId) }

    override fun callAudioApps(pcId: String): List<app.nectarlink.core.VoiceChatApp> = guard("callAudioApps", emptyList()) { inner.callAudioApps(pcId) }

    override fun callAudioAppRequested(pcId: String, pkg: String?, callId: String?): Boolean = guard("callAudioAppRequested", false) { inner.callAudioAppRequested(pcId, pkg, callId) }

    override fun callAudioStopRequested(pcId: String) = guard("callAudioStopRequested", Unit) { inner.callAudioStopRequested(pcId) }

    override fun webcamKeyframeRequested(pcId: String) = guard("webcamKeyframeRequested", Unit) { inner.webcamKeyframeRequested(pcId) }

    override fun webcamControlRequested(pcId: String, control: WebcamControlRequest): WebcamControlsInfo = guardThrowing(
        "webcamControlRequested",
        isExpected = { it is WebcamControlFailure },
        translate = { WebcamControlFailure.Failed(it.javaClass.name) },
    ) { inner.webcamControlRequested(pcId, control) }

    override fun cameraCaptureRequested(pcId: String, requestId: String, mode: String): Boolean = guard("cameraCaptureRequested", false) { inner.cameraCaptureRequested(pcId, requestId, mode) }

    override fun cameraCaptureCancelled(pcId: String, requestId: String) = guard("cameraCaptureCancelled", Unit) { inner.cameraCaptureCancelled(pcId, requestId) }

    override fun phoneApps(withOff: Boolean): List<PhoneApp> = guard("phoneApps", emptyList()) { inner.phoneApps(withOff) }
    override fun phoneAppIcons(apps: List<AppIconKey>): List<PhoneAppIcon> = guard("phoneAppIcons", emptyList()) { inner.phoneAppIcons(apps) }
    override fun allPhoneApps(): List<PhoneApp> = guard("allPhoneApps", emptyList()) { inner.allPhoneApps() }

    override fun smsThreads(limit: UInt): List<SmsThread> = guardRead("smsThreads") { inner.smsThreads(limit) }

    override fun smsThreadsBefore(before: SmsPlace, limit: UInt): List<SmsThread> = guardRead("smsThreadsBefore") { inner.smsThreadsBefore(before, limit) }

    override fun smsThreadsWith(people: List<String>): List<SmsThread> = guardRead("smsThreadsWith") { inner.smsThreadsWith(people) }

    override fun smsSearch(text: String, before: SmsPlace?, limit: UInt): SmsResults = guardRead("smsSearch") { inner.smsSearch(text, before, limit) }

    override fun smsMessages(thread: String, before: Long?, limit: UInt): List<SmsMessage> = guardRead("smsMessages") { inner.smsMessages(thread, before, limit) }

    override fun smsSend(to: List<String>, body: String): Boolean = guard("smsSend", false) { inner.smsSend(to, body) }

    override fun sendSmsWithAttachments(to: List<String>, body: String, attachments: List<SmsAttachment>): Boolean = guard("sendSmsWithAttachments", false) { inner.sendSmsWithAttachments(to, body, attachments) }

    override fun smsSims(): List<CallSim> = guard("smsSims", emptyList()) { inner.smsSims() }

    override fun smsSendOn(to: List<String>, body: String, attachments: List<SmsAttachment>, sim: String): Boolean = guard("smsSendOn", false) { inner.smsSendOn(to, body, attachments, sim) }

    override fun smsSendGroup(to: List<String>, body: String, attachments: List<SmsAttachment>, sim: String?): Boolean = guard("smsSendGroup", false) { inner.smsSendGroup(to, body, attachments, sim) }

    override fun smsMarkRead(thread: String): Boolean = guard("smsMarkRead", false) { inner.smsMarkRead(thread) }

    override fun smsMarkUnread(thread: String, message: String?): Boolean =
        guard("smsMarkUnread", false) { inner.smsMarkUnread(thread, message) }

    override fun smsDelete(thread: String, messages: List<String>, before: Long?): Boolean =
        guard("smsDelete", false) { inner.smsDelete(thread, messages, before) }

    override fun smsPart(id: String): SmsPartData? = guard("smsPart", null) { inner.smsPart(id) }

    override fun backupRows(set: app.nectarlink.core.BackupSet, after: Long, limit: UInt): app.nectarlink.core.BackupPage? =
        guard("backupRows", null) { inner.backupRows(set, after, limit) }

    override fun backupPart(id: Long, offset: ULong, max: UInt): app.nectarlink.core.BackupPartChunk? =
        guard("backupPart", null) { inner.backupPart(id, offset, max) }

    override fun backupContacts(after: Long, limit: UInt, seen: String?): app.nectarlink.core.BackupContactsPage? =
        guard("backupContacts", null) { inner.backupContacts(after, limit, seen) }

    override fun setPhoneToggle(id: String, value: PhoneToggleValue): Boolean = guard("setPhoneToggle", false) { inner.setPhoneToggle(id, value) }

    override fun phoneWallpaper(): app.nectarlink.core.PhoneWallpaper =
        guard("phoneWallpaper", app.nectarlink.core.PhoneWallpaper(jpeg = null, why = "none")) { inner.phoneWallpaper() }

    override fun unlockWrap(pc: String, pcName: String, userName: String, user: String, key: ByteArray): ByteArray = guardThrowing(
        "unlockWrap",
        isExpected = { it is UnlockRefusal },
        translate = { UnlockRefusal.Declined() },
    ) {
        inner.unlockWrap(pc, pcName, userName, user, key)
    }

    override fun unlockUnwrap(pc: String, pcName: String, userName: String, user: String, wrapped: ByteArray): ByteArray = guardThrowing(
        "unlockUnwrap",
        isExpected = { it is UnlockRefusal },
        translate = { UnlockRefusal.Declined() },
    ) {
        inner.unlockUnwrap(pc, pcName, userName, user, wrapped)
    }

    override fun unlockForget(pc: String, user: String?) = guard("unlockForget", Unit) { inner.unlockForget(pc, user) }

    override fun linuxUnlockEnroll(pc: String, pcName: String, userName: String, uid: UInt, timeoutMs: ULong, attempt: LinuxUnlockAttempt): ByteArray = guardThrowing(
        "linuxUnlockEnroll",
        isExpected = { it is UnlockRefusal },
        translate = { UnlockRefusal.Declined() },
    ) {
        inner.linuxUnlockEnroll(pc, pcName, userName, uid, timeoutMs, attempt)
    }

    override fun linuxUnlockSign(pc: String, uid: UInt, transcript: ByteArray, attempt: LinuxUnlockAttempt): ByteArray = guardThrowing(
        "linuxUnlockSign",
        isExpected = { it is UnlockRefusal },
        translate = { UnlockRefusal.Declined() },
    ) {
        inner.linuxUnlockSign(pc, uid, transcript, attempt)
    }

    override fun linuxUnlockForget(pc: String, uid: UInt?) = guard("linuxUnlockForget", Unit) { inner.linuxUnlockForget(pc, uid) }

    override fun storageList(path: String): List<StorageEntry> = guardStorage("storageList") {
        inner.storageList(path)
    }

    override fun storageId(path: String): String? = guard("storageId", null) { inner.storageId(path) }

    override fun storageSpace(path: String): StorageSpace? = guard("storageSpace", null) { inner.storageSpace(path) }

    override fun storageOpenRead(path: String): StorageReadFile = guardStorage("storageOpenRead") {
        inner.storageOpenRead(path)
    }

    override fun storageStagingDir(path: String): String? = guard("storageStagingDir", null) {
        inner.storageStagingDir(path)
    }

    override fun storageWrite(path: String, stagedPath: String, modified: Long?): StorageWriteDone = guardStorage("storageWrite") {
        inner.storageWrite(path, stagedPath, modified)
    }

    override fun storageMkdir(path: String) = guardStorage("storageMkdir") {
        inner.storageMkdir(path)
    }

    override fun storageRename(from: String, to: String, replace: Boolean) = guardStorage("storageRename") {
        inner.storageRename(from, to, replace)
    }

    override fun storageDelete(path: String, confirmed: Boolean) = guardStorage("storageDelete") {
        inner.storageDelete(path, confirmed)
    }

    override fun storageRemoveEmptyFolder(path: String) = guardStorage("storageRemoveEmptyFolder") {
        inner.storageRemoveEmptyFolder(path)
    }

    override fun storageThumb(path: String): ByteArray = guardStorage("storageThumb") {
        inner.storageThumb(path)
    }
}
