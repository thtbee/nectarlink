// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import VideoToolbox
#if canImport(ScreenCaptureKit)
import ScreenCaptureKit
#endif

/// What the core asks of the iPhone. Whatever isn't here answers "can't", from the defaults
/// in `Packages/NectarlinkCore`.
///
/// The calls come on the core's own threads. They may take a moment there, but never wait
/// for the main thread's work, except the unlock ones, which wait for the owner.
final class IOSPlatform: Platform {
    /// Where a call goes that ends on a screen.
    struct Screens: Sendable {
        var ring: @MainActor @Sendable (Bool) -> Void
        /// Shows a link from a PC, by its ID.
        var link: @MainActor @Sendable (String, URL) -> Void
        var task: @MainActor @Sendable (String, TaskNotify) -> Void
        /// A PC asked for photos just now.
        var photosAskedFor: @MainActor @Sendable () -> Void
        /// A PC would like to see this iPhone's screen, or doesn't any more.
        var mirrorAskedFor: @MainActor @Sendable (MirrorRequest) -> Void = { _ in }
        var mirrorStopped: @MainActor @Sendable (String, UInt64?) async -> Void = { _, _ in }
        /// The PC missed something and needs a whole picture.
        var wholePictureAskedFor: @Sendable (String) -> Void = { _ in }
        /// A PC would like a photo or a scan, or doesn't any more: its ID, and its name for the request.
        var captureAskedFor: @MainActor @Sendable (CaptureRequest) -> Void = { _ in }
        var captureCancelled: @MainActor @Sendable (String, String) -> Void = { _, _ in }
        /// A PC would like to have this iPhone's camera, or doesn't any more.
        var webcamAskedFor: @MainActor @Sendable (WebcamRequest) -> Void = { _ in }
        var webcamStopped: @MainActor @Sendable (String) async -> Void = { _ in }
        /// A PC would like to hear the microphone, or doesn't any more.
        var micAskedFor: @MainActor @Sendable (String) -> Void = { _ in }
        var micStopped: @MainActor @Sendable (String) -> Void = { _ in }
        var webcamPictureAskedFor: @MainActor @Sendable (String) -> Void = { _ in }
        /// A PC offers to play here what plays there: its ID, its player, the title, a file.
        var watch: @MainActor @Sendable (String, String, String?, WatchFileOffer?) -> Void = { _, _, _, _ in }
    }

    private let screens: Screens
    private let pasteboard = Pasteboard()
    private let unlock: UnlockKeys
    /// Opens a file the send queue kept by name. The core closes the descriptor.
    private let openFile: @Sendable (String) -> Int32?
    private let facts: @Sendable () -> ReportDevice?
    private let photos: PhotoLibrary
    private let reads: PhotoReads
    private let book: ContactBook
    /// Whether PCs may see this now. Asked for each call: the user can turn it off any time.
    private let isShared: @Sendable (PCAccess.Thing) -> Bool
    private let folders: SharedFolders

    init(
        screens: Screens,
        unlock: UnlockKeys,
        photos: PhotoLibrary,
        book: ContactBook,
        isShared: @escaping @Sendable (PCAccess.Thing) -> Bool,
        folders: SharedFolders = .shared,
        openFile: @escaping @Sendable (String) -> Int32?,
        facts: @escaping @Sendable () -> ReportDevice?
    ) {
        self.screens = screens
        self.unlock = unlock
        self.photos = photos
        reads = PhotoReads(version: { photos.version($0) }, find: { try photos.openToRead($0, stop: $1) })
        self.book = book
        self.isShared = isShared
        self.folders = folders
        self.openFile = openFile
        self.facts = facts
    }

    // MARK: This iPhone's screen

    /// True once the user can be asked: the picture comes when they've said yes.
    func mirrorRequested(pcId: String, options: MirrorOptions) -> Bool {
        guard IOSCapabilities.showsScreen, MirrorCenter.canTake(options) else { return false }
        let request = MirrorRequest(pc: pcId, options)
        Task { @MainActor in screens.mirrorAskedFor(request) }
        return true
    }

    func mirrorStopRequested(pcId: String, session: UInt32) {
        guard session == 0 else { return }
        Task { @MainActor in await screens.mirrorStopped(pcId, nil) }
    }

    /// `MirrorCenter` compares the numbers. With `askedHere` it's the PC's screen that isn't shown any
    /// more, which says so itself, and this iPhone's goes on.
    func mirrorRunStopped(pcId: String, session: UInt32, run: UInt64, askedHere: Bool) {
        guard session == 0, !askedHere else { return }
        Task { @MainActor in await screens.mirrorStopped(pcId, run) }
    }

    func mirrorKeyframeRequested(pcId: String, session: UInt32) {
        guard session == 0 else { return }
        screens.wholePictureAskedFor(pcId)
    }

    // MARK: Folders

    func storageList(path: String) throws -> [StorageEntry] { try folders.list(path) }
    func storageOpenRead(path: String) throws -> StorageReadFile { try folders.read(path) }
    func storageWrite(path: String, stagedPath: String, modified: Int64?) throws -> StorageWriteDone {
        try folders.write(path, staged: stagedPath, modified: modified)
    }
    func storageMkdir(path: String) throws { try folders.makeFolder(path) }
    func storageRename(from: String, to: String, replace: Bool) throws { try folders.rename(from, to: to, replace: replace) }
    func storageDelete(path: String, confirmed: Bool) throws { try folders.delete(path, confirmed: confirmed) }
    func storageRemoveEmptyFolder(path: String) throws { try folders.removeEmptyFolder(path) }
    func storageThumb(path: String) throws -> Data { try FolderPictures.thumbnail(of: path, in: folders) }

    // MARK: The camera

    /// True at once: the PC waits two seconds for an answer, and what the user says comes later.
    func cameraCaptureRequested(pcId: String, requestId: String, mode: String) -> Bool {
        guard CaptureCamera.hasCamera else { return false }
        let request = CaptureRequest(pc: pcId, id: requestId, isScan: mode == "scan")
        Task { @MainActor in screens.captureAskedFor(request) }
        return true
    }

    func cameraCaptureCancelled(pcId: String, requestId: String) {
        Task { @MainActor in screens.captureCancelled(pcId, requestId) }
    }

    // MARK: This iPhone's camera

    /// True once the user can be asked. What they say comes later, as a picture or a no.
    func webcamRequested(pcId: String, options: WebcamOptions) -> Bool {
        let request = WebcamRequest(pc: pcId, options)
        Task { @MainActor in screens.webcamAskedFor(request) }
        return true
    }

    func webcamStopRequested(pcId: String) {
        Task { @MainActor in await screens.webcamStopped(pcId) }
    }

    func webcamKeyframeRequested(pcId: String) {
        Task { @MainActor in screens.webcamPictureAskedFor(pcId) }
    }

    // MARK: This iPhone's microphone

    /// True once the user can be asked.
    func micRequested(pcId: String) -> Bool {
        Task { @MainActor in screens.micAskedFor(pcId) }
        return true
    }

    func micStopRequested(pcId: String) {
        Task { @MainActor in screens.micStopped(pcId) }
    }

    // MARK: Find my iPhone

    func startRinging() {
        Task { @MainActor in screens.ring(true) }
    }

    func stopRinging() {
        Task { @MainActor in screens.ring(false) }
    }

    // MARK: Clipboard

    func setClipboard(text: String) -> Bool { pasteboard.write(text) }

    func setClipboardRich(text: String, html: String?, rtf: String?) -> Bool {
        pasteboard.write(text, html: html, rtf: rtf)
    }

    func setClipboardPrivate(text: String) -> Bool { pasteboard.writePrivate(text) }

    func clearClipboardPrivate(text: String) { pasteboard.clearPrivate() }

    func setClipboardImage(mime: String, bytes: Data) -> Bool { pasteboard.writeImage(bytes, mime: mime) }

    // MARK: From a PC

    func openLink(fromId: String, url: String) -> Bool {
        guard let link = URL(string: url), let scheme = link.scheme?.lowercased(), ["http", "https"].contains(scheme) else { return false }
        Task { @MainActor in screens.link(fromId, link) }
        return true
    }

    func watchOffered(fromId: String, player: String, title: String?, file: WatchFileOffer?) -> Bool {
        Task { @MainActor in screens.watch(fromId, player, title, file) }
        return true
    }

    func taskNotify(fromId: String, task: TaskNotify) -> Bool {
        Task { @MainActor in screens.task(fromId, task) }
        return true
    }

    func openUri(uri: String) -> Int32? { openFile(uri) }

    func diagFacts() -> ReportDevice? { facts() }

    // MARK: Photos

    func photoAlbums() throws -> [PhotoAlbum] {
        try lookAtPhotos()
        return photos.albums()
    }

    func photoList(album: String?, before: Int64?, beforeId: String, limit: UInt32) throws -> [PhotoItem] {
        try lookAtPhotos()
        return try photos.list(album: album, before: before, beforeID: beforeId, limit: Int(limit))
    }

    func photoThumbs(ids: [String]) -> [PhotoThumb] {
        (try? lookAtPhotos()) == nil ? [] : photos.thumbs(ids)
    }

    func openPhoto(id: String, shows: [String]) -> FileToSend? {
        (try? lookAtPhotos()) == nil ? nil : photos.open(id, shows: shows)
    }

    func openPhotoAsJpeg(id: String) -> FileToSend? {
        (try? lookAtPhotos()) == nil ? nil : photos.openAsJPEG(id)
    }

    func openLiveVideo(id: String) -> FileToSend? {
        (try? lookAtPhotos()) == nil ? nil : photos.openLiveVideo(id)
    }

    /// Each MB of a video the PC plays comes through here.
    func openPhotoToRead(id: String) throws -> FileToSend? {
        let isAllowed = (try? lookAtPhotos()) != nil
        // From iCloud it can take minutes, and iOS would lock the iPhone meanwhile.
        let awake = Task { @MainActor in
            while (try? await Task.sleep(for: .seconds(20))) != nil { screens.photosAskedFor() }
        }
        defer { awake.cancel() }
        return try reads.open(id, isAllowed: isAllowed)
    }

    func photoReadOver(id: String) { reads.over(id) }

    /// An original may have to come from iCloud first.
    func photosOpenSlowly() -> Bool { true }

    func photoFileDone(path: String) {
        let photos = photos
        Task.detached(priority: .utility) { photos.isDone(path) }
    }

    /// None is gone yet: iOS asks first, and the PC hears of it as a change.
    func photoDelete(ids: [String]) -> UInt32 {
        if (try? lookAtPhotos()) != nil { photos.askToDelete(ids) }
        return 0
    }

    /// The user picked single photos: the PC says that there may be more.
    func photosLimited() -> Bool { PCAccess.arePhotosLimited }

    private func lookAtPhotos() throws {
        guard isShared(.photos) else { throw ReadFailure.Failed(reason: "photos are off") }
        Task { @MainActor in screens.photosAskedFor() }
    }

    // MARK: Contacts

    func contacts(query: String?, offset: UInt32, limit: UInt32) throws -> [Contact] {
        guard isShared(.contacts) else { throw ReadFailure.Failed(reason: "contacts are off") }
        return try book.list(query: query, offset: Int(offset), limit: Int(limit))
    }

    func backupContacts(after: Int64, limit: UInt32, seen: String?) -> BackupContactsPage? {
        guard isShared(.contacts) else {
            return BackupContactsPage(readable: false, same: false, cards: [], next: nil, mark: nil, leftOut: 0)
        }
        return book.backup(after: after, limit: Int(limit), seen: seen)
    }

    // MARK: Unlocking PCs

    func unlockWrap(pc: String, pcName: String, userName: String, user: String, key: Data) throws -> Data {
        try unlock.wrap(pc: pc, pcName: pcName, account: user, accountName: userName, secret: key)
    }

    func unlockUnwrap(pc: String, pcName: String, userName: String, user: String, wrapped: Data) throws -> Data {
        try unlock.unwrap(pc: pc, pcName: pcName, account: user, accountName: userName, wrapped: wrapped)
    }

    func unlockForget(pc: String, user: String?) {
        unlock.forget(.windows, pc: pc, account: user)
    }

    func linuxUnlockEnroll(
        pc: String, pcName: String, userName: String, uid: UInt32, timeoutMs: UInt64, attempt: LinuxUnlockAttempt
    ) throws -> Data {
        try unlock.enrollLinux(
            pc: pc, pcName: pcName, uid: uid, accountName: userName,
            within: .milliseconds(Int64(clamping: timeoutMs)), isCancelled: { attempt.isCancelled() }
        )
    }

    func linuxUnlockSign(pc: String, uid: UInt32, transcript: Data, attempt: LinuxUnlockAttempt) throws -> Data {
        try unlock.signLinux(pc: pc, uid: uid, transcript: transcript, isCancelled: { attempt.isCancelled() })
    }

    func linuxUnlockForget(pc: String, uid: UInt32?) {
        unlock.forget(.linux, pc: pc, account: uid.map(String.init))
    }
}

/// The capabilities an iPhone has beyond those every device has. The core adds nothing to them.
enum IOSCapabilities {
    /// Whether iOS lets the app share the whole screen: from iOS 27 on, where it's allowed.
    static var showsScreen: Bool {
        #if canImport(ScreenCaptureKit)
        if #available(iOS 27, *) { return SCContentSharingPicker.shared.isAvailable }
        #endif
        return false
    }

    static func now(canUnlock: Bool, photos: Bool = false, contacts: Bool = false, screen: Bool = false, camera: Bool = false) -> [String] {
        // Takes a PC's clipboard, sends its own at a tap, and can be asked to allow something.
        var ids = [
            CapabilityID.clipWrite, CapabilityID.clipShare, CapabilityID.permAsk, CapabilityID.mirrorView, CapabilityID.mirrorRun, CapabilityID.mediaWatch, CapabilityID.photosBackup,
            CapabilityID.cameraStream, CapabilityID.micStream,
        ]
        // NectarLink's own folder is always there. Which PC may look is a switch of each PC.
        ids += [CapabilityID.storageRead, CapabilityID.storageWrite, CapabilityID.storageThumb]
        // A PC then sends its screen in half the data.
        if VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC) { ids.append(CapabilityID.mirrorDecodeHevc) }
        if canUnlock { ids += [CapabilityID.unlockKey, CapabilityID.unlockLinuxKey] }
        // iOS asks on the iPhone before a photo is deleted, and leaves the place in what it gives the app.
        // A PC moves photos only from a phone that says both, and that it's one that would say so.
        if photos {
            ids += [
                CapabilityID.photosRead, CapabilityID.photosStream, CapabilityID.photosPlace, CapabilityID.photosTrashCheck,
                CapabilityID.photosDeleteAsk,
            ]
        }
        if screen { ids += [CapabilityID.mirrorCapture, CapabilityID.mirrorAudioPlayback] }
        if camera { ids.append(CapabilityID.cameraCapture) }
        if contacts { ids += [CapabilityID.contactsRead, CapabilityID.backupContacts] }
        return ids
    }
}
