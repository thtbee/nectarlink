// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// What the core can ask of a phone and an iPhone doesn't do: every method answers "can't".
/// The app's platform class writes only the ones it does, with the exact names and types of
/// the generated `Platform`; one that differs in either is never called.
///
/// Calls come on the core's threads. They may take a moment, but must never wait for the
/// main thread while the main thread waits for the core.
extension Platform {
    // MARK: Ringing, notifications

    public func startRinging() {}
    public func stopRinging() {}
    public func dismissNotification(key: String) throws { throw NotificationFailure.Unsupported }
    public func runNotificationAction(key: String, action: String, reply: String?) throws { throw NotificationFailure.Unsupported }

    // MARK: Clipboard

    public func setClipboard(text: String) -> Bool { false }
    public func setClipboardRich(text: String, html: String?, rtf: String?) -> Bool { false }
    public func setClipboardPrivate(text: String) -> Bool { false }
    public func clearClipboardPrivate(text: String) {}
    public func setClipboardImage(mime: String, bytes: Data) -> Bool { false }

    // MARK: Media

    public func mediaCommand(player: String, action: MediaAction, position: UInt64?) throws { throw MediaFailure.Unsupported }

    // MARK: Links and offers

    public func adbMayBeConnected() -> Bool { false }
    public func openLink(fromId: String, url: String) -> Bool { false }
    public func watchOffered(fromId: String, player: String, title: String?, file: WatchFileOffer?) -> Bool { false }
    public func taskNotify(fromId: String, task: TaskNotify) -> Bool { false }

    // MARK: Photos and files to send

    public func openPhoto(id: String, shows: [String]) -> FileToSend? { nil }
    public func openPhotoAsJpeg(id: String) -> FileToSend? { nil }
    public func openUri(uri: String) -> Int32? { nil }
    public func photoAlbums() throws -> [PhotoAlbum] { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func photoList(
        album: String?,
        before: Int64?,
        beforeId: String,
        limit: UInt32
    ) throws -> [PhotoItem] { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func photosLimited() -> Bool { false }
    public func openLiveVideo(id _: String) -> FileToSend? { nil }
    public func openPhotoToRead(id _: String) throws -> FileToSend? { nil }
    public func photoReadOver(id _: String) {}
    public func photosOpenSlowly() -> Bool { false }
    public func photoFileDone(path _: String) {}
    public func photoThumbs(ids: [String]) -> [PhotoThumb] { [] }
    public func photoDelete(ids: [String]) -> UInt32 { 0 }

    // MARK: Calls and contacts

    public func endCallIfIdle(id: String) -> Bool { false }
    public func callCommand(id: String, command: CallCommand) -> Bool { false }
    public func callLog(before: Int64?, limit: UInt32) throws -> [CallLogEntry] { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func callDial(number: String) -> Bool { false }
    public func callSims() -> [CallSim] { [] }
    public func callDialOn(number: String, sim: String) -> Bool { false }
    public func contacts(query: String?, offset: UInt32, limit: UInt32) throws -> [Contact] { throw ReadFailure.Failed(reason: "not on an iPhone") }

    // MARK: Reports

    public func diagFacts() -> ReportDevice? { nil }

    // MARK: Screen, apps and pointer

    public func mirrorRequested(pcId: String, options: MirrorOptions) -> Bool { false }
    public func appUninstallRequested(pcId: String, pkg: String) -> Bool { false }
    public func appManageRequested(pcId: String, pkg: String, action: String) -> AppManageResult { .unsupported }
    public func mirrorStopRequested(pcId: String, session: UInt32) {}
    public func mirrorRunStopped(pcId: String, session: UInt32, run: UInt64, askedHere: Bool) {}
    public func mirrorForbidden(pcId: String) {}
    public func mirrorKeyframeRequested(pcId: String, session: UInt32) {}
    public func mirrorOpenNotification(pcId: String, session: UInt32, key: String) {}
    public func mirrorResizeRequested(
        pcId: String,
        session: UInt32,
        width: UInt32,
        height: UInt32,
        zoom: UInt32,
        dpi: UInt32?
    ) {}
    public func mirrorPowerRequested(pcId: String, stayAwake: Bool, screenOff: Bool) {}
    public func mirrorRotateRequested(pcId: String, landscape: Bool) {}
    public func mirrorSoundRequested(pcId: String, on: Bool) {}
    public func mirrorVolumeChanged(pcId: String, level: UInt8) {}
    public func mirrorInput(pcId: String, session: UInt32, input: MirrorInputEvent) {}
    public func pointerEnter(pcId: String, edge: String, y: Float) -> PointerEntry { .unable }
    public func pointerMove(pcId: String, dx: Int32, dy: Int32, buttons: UInt8, wheel: Int8) {}
    public func pointerWhere(pcId: String) -> PointerPosition? { nil }
    public func pointerLeave(pcId: String) {}

    // MARK: This screen on another phone

    public func phoneScreenLook() -> PhoneScreenLook { .noSign }
    public func phoneScreenAsked(peerId: String, question: PhoneScreenQuestion) -> PhoneScreenAsk { .cantAsk }
    public func phoneScreenOver(peerId: String, ask: UInt64, why: PhoneScreenEnd) {}
    public func phoneScreenInput(peerId: String, input: MirrorInputEvent) {}

    // MARK: Camera, microphone, call sound

    public func webcamRequested(pcId: String, options: WebcamOptions) -> Bool { false }
    public func webcamStopRequested(pcId: String) {}
    public func micRequested(pcId: String) -> Bool { false }
    public func micStopRequested(pcId: String) {}
    public func proximityAllowOnce(pcId: String, pcName: String, what: String) -> Bool { false }
    public func callAudioRequested(pcId: String, callId: String) -> Bool { false }
    public func callAudioApps(pcId: String) -> [VoiceChatApp] { [] }
    public func callAudioAppRequested(pcId: String, pkg: String?, callId: String?) -> Bool { false }
    public func callAudioStopRequested(pcId: String) {}
    public func webcamKeyframeRequested(pcId: String) {}
    public func webcamControlRequested(pcId: String, control: WebcamControlRequest) throws -> WebcamControlsInfo { throw WebcamControlFailure.Unsupported }
    public func cameraCaptureRequested(pcId: String, requestId: String, mode: String) -> Bool { false }
    public func cameraCaptureCancelled(pcId: String, requestId: String) {}

    // MARK: Apps

    public func phoneApps(withOff: Bool) -> [PhoneApp] { [] }
    public func allPhoneApps() -> [PhoneApp] { [] }
    public func phoneAppIcons(apps: [AppIconKey]) -> [PhoneAppIcon] { [] }

    // MARK: Texts

    public func smsThreads(limit: UInt32) throws -> [SmsThread] { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func smsThreadsBefore(before: SmsPlace, limit: UInt32) throws -> [SmsThread] { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func smsThreadsWith(people: [String]) throws -> [SmsThread] { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func smsSearch(text: String, before: SmsPlace?, limit: UInt32) throws -> SmsResults { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func smsMessages(thread: String, before: Int64?, limit: UInt32) throws -> [SmsMessage] { throw ReadFailure.Failed(reason: "not on an iPhone") }
    public func smsSend(to: [String], body: String) -> Bool { false }
    public func sendSmsWithAttachments(to: [String], body: String, attachments: [SmsAttachment]) -> Bool { false }
    public func smsSims() -> [CallSim] { [] }
    public func smsSendOn(to: [String], body: String, attachments: [SmsAttachment], sim: String) -> Bool { false }
    public func smsSendGroup(to: [String], body: String, attachments: [SmsAttachment], sim: String?) -> Bool { false }
    public func smsMarkRead(thread: String) -> Bool { false }
    public func smsMarkUnread(thread: String, message: String?) -> Bool { false }
    public func smsDelete(thread: String, messages: [String], before: Int64?) -> Bool { false }
    public func smsPart(id: String) -> SmsPartData? { nil }

    // MARK: Backup

    public func backupRows(set: BackupSet, after: Int64, limit: UInt32) -> BackupPage? { nil }
    public func backupPart(id: Int64, offset: UInt64, max: UInt32) -> BackupPartChunk? { nil }
    public func backupContacts(after: Int64, limit: UInt32, seen: String?) -> BackupContactsPage? { nil }

    // MARK: Settings and wallpaper

    public func setPhoneToggle(id: String, value: PhoneToggleValue) -> Bool { false }
    public func phoneWallpaper() -> PhoneWallpaper { PhoneWallpaper(jpeg: nil, why: "none") }

    // MARK: Unlock

    public func unlockWrap(
        pc: String,
        pcName: String,
        userName: String,
        user: String,
        key: Data
    ) throws -> Data { throw UnlockRefusal.Unsupported }
    public func unlockUnwrap(
        pc: String,
        pcName: String,
        userName: String,
        user: String,
        wrapped: Data
    ) throws -> Data { throw UnlockRefusal.Unsupported }
    public func unlockForget(pc: String, user: String?) {}
    public func linuxUnlockEnroll(
        pc: String,
        pcName: String,
        userName: String,
        uid: UInt32,
        timeoutMs: UInt64,
        attempt: LinuxUnlockAttempt
    ) throws -> Data { throw UnlockRefusal.Unsupported }
    public func linuxUnlockSign(
        pc: String,
        uid: UInt32,
        transcript: Data,
        attempt: LinuxUnlockAttempt
    ) throws -> Data { throw UnlockRefusal.Unsupported }
    public func linuxUnlockForget(pc: String, uid: UInt32?) {}

    // MARK: Storage

    public func storageId(path: String) -> String? { nil }
    public func storageList(path: String) throws -> [StorageEntry] { throw StorageFailure.Unsupported }
    public func storageOpenRead(path: String) throws -> StorageReadFile { throw StorageFailure.Unsupported }
    public func storageStagingDir(path: String) -> String? { nil }
    public func storageWrite(path: String, stagedPath: String, modified: Int64?) throws -> StorageWriteDone { throw StorageFailure.Unsupported }
    public func storageMkdir(path: String) throws { throw StorageFailure.Unsupported }
    public func storageRename(from: String, to: String, replace: Bool) throws { throw StorageFailure.Unsupported }
    public func storageDelete(path: String, confirmed: Bool) throws { throw StorageFailure.Unsupported }
    public func storageRemoveEmptyFolder(path: String) throws { throw StorageFailure.Unsupported }
    public func storageSpace(path: String) -> StorageSpace? { nil }
    public func storageThumb(path: String) throws -> Data { throw StorageFailure.Unsupported }

    // MARK: Input

    public func deviceInput(peer: String, input: DeviceInput) -> Bool { false }
}
