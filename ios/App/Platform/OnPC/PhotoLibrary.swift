// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation
import ImageIO
import NectarlinkCore
import Photos
import Synchronization
import UIKit
import UniformTypeIdentifiers

/// This iPhone's photos and videos for a PC (docs/protocol/photos.md). Its calls block: they
/// come on the core's threads, and what's only in iCloud is fetched first.
struct PhotoLibrary: Sendable {
    static let thumbnailSide = 256
    static let thumbnailLimit = 32 * 1024
    static let previewSide = 512
    static let previewLimit = 96 * 1024
    /// The largest number of items in one request for thumbnails or for deleting.
    static let batch = 24
    /// The longest an original may take to come from iCloud.
    static let exportLimit = DispatchTimeInterval.seconds(15 * 60)

    /// Where originals wait while the core sends them.
    let exports: URL
    /// Told how far an original is on its way from iCloud, 0 to 1.
    var fetched: @Sendable (Double) -> Void = { _ in }

    // MARK: IDs

    /// Photos' IDs have slashes in them, which a photo's ID may not have on the wire.
    static func id(_ localIdentifier: String) -> String { localIdentifier.replacingOccurrences(of: "/", with: ":") }
    static func localIdentifier(_ id: String) -> String { id.replacingOccurrences(of: ":", with: "/") }

    // MARK: Lists

    /// All photos and Screenshots first, then the rest by how much is in them.
    func albums() -> [PhotoAlbum] {
        let first: [PHAssetCollectionSubtype] = [.smartAlbumUserLibrary, .smartAlbumScreenshots]
        let more: [PHAssetCollectionSubtype] = [.smartAlbumFavorites, .smartAlbumVideos, .smartAlbumSelfPortraits, .smartAlbumLivePhotos]
        let smart = { (subtype: PHAssetCollectionSubtype) in
            Self.all(PHAssetCollection.fetchAssetCollections(with: .smartAlbum, subtype: subtype, options: nil))
        }
        let own = Self.all(PHAssetCollection.fetchAssetCollections(with: .album, subtype: .any, options: nil))
        return first.flatMap(smart).compactMap(album)
            + (more.flatMap(smart) + own).compactMap(album).sorted { $0.count > $1.count }
    }

    private func album(_ collection: PHAssetCollection) -> PhotoAlbum? {
        let options = PHFetchOptions()
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        let assets = PHAsset.fetchAssets(in: collection, options: options)
        guard let newest = assets.firstObject else { return nil }
        return PhotoAlbum(
            id: Self.id(collection.localIdentifier), name: collection.localizedTitle ?? "", count: UInt32(assets.count),
            cover: Self.id(newest.localIdentifier)
        )
    }

    /// A page, newest first. `before` and `beforeID` are the last item of the page before.
    func list(album: String?, before: Int64?, beforeID: String, limit: Int) throws -> [PhotoItem] {
        let options = PHFetchOptions()
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        let assets: PHFetchResult<PHAsset>
        if let album {
            let found = PHAssetCollection.fetchAssetCollections(withLocalIdentifiers: [Self.localIdentifier(album)], options: nil)
            guard let collection = found.firstObject else { throw ReadFailure.Failed(reason: "no such album") }
            assets = PHAsset.fetchAssets(in: collection, options: options)
        } else {
            assets = PHAsset.fetchAssets(with: options)
        }
        let first = before.map { Self.first(of: assets.count, notAfter: $0) { Self.date(assets.object(at: $0)) } } ?? 0
        let dated = (first..<assets.count).lazy.map { index in
            let asset = assets.object(at: index)
            return (id: Self.id(asset.localIdentifier), date: Self.date(asset), asset: asset)
        }
        return Self.page(dated, before: before, beforeID: beforeID, limit: limit) { ($0.id, $0.date) }
            .map { Self.item($0.asset, id: $0.id, date: $0.date) }
    }

    /// The first of `count` items, newest first, that isn't newer than `before`. Looks at few of
    /// them, so the last page of a large library comes as soon as the first.
    static func first(of count: Int, notAfter before: Int64, date: (Int) -> Int64) -> Int {
        var low = 0, high = count
        while low < high {
            let middle = (low + high) / 2
            if date(middle) > before { low = middle + 1 } else { high = middle }
        }
        return low
    }

    /// The first `limit` items after the given one. `items` are newest first, but those of one
    /// moment are in no order: they're put in that of their IDs, so none is skipped or comes twice.
    static func page<Items: Sequence>(
        _ items: Items, before: Int64?, beforeID: String, limit: Int, key: (Items.Element) -> (id: String, date: Int64)
    ) -> [Items.Element] {
        var page: [Items.Element] = []
        var moment: [Items.Element] = []
        var momentDate: Int64?
        func finish() {
            page += moment.sorted { key($0).id > key($1).id }
            moment = []
        }
        for item in items {
            let (id, date) = key(item)
            if let before, date > before || (date == before && id >= beforeID) { continue }
            if date != momentDate {
                finish()
                if page.count >= limit { break }
                momentDate = date
            }
            moment.append(item)
        }
        finish()
        return Array(page.prefix(limit))
    }

    /// One without a date is the oldest: that's where Photos puts it, and the pages go by it.
    private static func date(_ asset: PHAsset) -> Int64 {
        Int64((asset.creationDate?.timeIntervalSince1970 ?? 0) * 1000)
    }

    private static func item(_ asset: PHAsset, id: String, date: Int64) -> PhotoItem {
        let resources = PHAssetResource.assetResources(for: asset)
        let resource = original(asset, in: resources)
        return PhotoItem(
            id: id, name: resource.map { name($0, in: resources) } ?? "IMG", date: date, size: size(resource),
            width: UInt32(asset.pixelWidth), height: UInt32(asset.pixelHeight),
            duration: asset.mediaType == .video ? UInt32(asset.duration * 1000) : nil, album: nil,
            // Photos changes this date for more than edits, so only for a photo that has some.
            edited: asset.hasAdjustments ? asset.modificationDate.map { Int64($0.timeIntervalSince1970 * 1000) } : nil,
            live: liveVideo(in: resources) != nil
        )
    }

    /// 0 before iOS 27, where Photos doesn't tell an app the size before it has the file.
    private static func size(_ resource: PHAssetResource?) -> UInt64 {
        guard #available(iOS 27, *), let size = resource?.__dataSize else { return 0 }
        return size.uint64Value
    }

    // MARK: Pictures

    func thumbs(_ ids: [String]) -> [PhotoThumb] {
        assets(Array(ids.prefix(Self.batch))).compactMap { asset in
            Self.jpeg(asset, side: Self.thumbnailSide, limit: Self.thumbnailLimit)
                .map { PhotoThumb(id: Self.id(asset.localIdentifier), data: $0) }
        }
    }

    private static func jpeg(_ asset: PHAsset, side: Int, limit: Int) -> Data? {
        let options = PHImageRequestOptions()
        options.isSynchronous = true
        options.deliveryMode = .highQualityFormat
        options.resizeMode = .fast
        options.isNetworkAccessAllowed = true
        nonisolated(unsafe) var picture: UIImage?
        PHImageManager.default().requestImage(
            for: asset, targetSize: CGSize(width: side, height: side), contentMode: .aspectFit, options: options
        ) { image, _ in picture = image }
        return picture.flatMap { jpeg($0, side: side, limit: limit) }
    }

    /// `image` as a JPEG of at most `limit` bytes and `side` pixels: rather less sharp than too large.
    static func jpeg(_ image: UIImage, side: Int, limit: Int) -> Data? {
        let width = image.size.width * image.scale, height = image.size.height * image.scale
        guard width > 0, height > 0 else { return nil }
        let steps: [(scale: CGFloat, quality: CGFloat)] = [(1, 0.8), (1, 0.6), (1, 0.4), (0.7, 0.5), (0.5, 0.4)]
        for (scale, quality) in steps {
            let factor = min(1, CGFloat(side) / max(width, height)) * scale
            let size = CGSize(width: max(1, (width * factor).rounded()), height: max(1, (height * factor).rounded()))
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            format.opaque = true
            let data = UIGraphicsImageRenderer(size: size, format: format).jpegData(withCompressionQuality: quality) { _ in
                image.draw(in: CGRect(origin: .zero, size: size))
            }
            if data.count <= limit { return data }
        }
        return nil
    }

    // MARK: Originals

    /// The file of a photo or video as it looks in Photos, edits included. `shows`, when not
    /// empty, are the formats the PC takes: a photo in another one comes as a JPEG.
    func open(_ id: String, shows: [String]) -> FileToSend? {
        open(id) { !shows.isEmpty && !shows.contains($0) }
    }

    /// The same for a PC that keeps the photo and asked for JPEGs: only Apple's own format is turned into one.
    func openAsJPEG(_ id: String) -> FileToSend? {
        open(id) { ["heic", "heif"].contains($0) }
    }

    /// `converts` says for a photo's file name ending whether it becomes a JPEG.
    private func open(_ id: String, converts: (String) -> Bool) -> FileToSend? {
        guard let asset = assets([id]).first else { return nil }
        let resources = PHAssetResource.assetResources(for: asset)
        guard let resource = Self.original(asset, in: resources) else { return nil }
        let folder = exports.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        let file = folder.appending(path: "original", directoryHint: .notDirectory)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try write(resource, to: file)
            let name = Self.name(resource, in: resources)
            let ending = (name as NSString).pathExtension.lowercased()
            if asset.mediaType == .image, converts(ending) {
                let picture = folder.appending(path: "picture.jpg", directoryHint: .notDirectory)
                if Self.convert(file, to: picture) {
                    try? FileManager.default.removeItem(at: file)
                    return .path(name: (name as NSString).deletingPathExtension + ".jpg", path: picture.path(percentEncoded: false), folder: nil)
                }
            }
            return .path(name: name, path: file.path(percentEncoded: false), folder: nil)
        } catch {
            try? FileManager.default.removeItem(at: folder)
            return nil
        }
    }

    /// The video of a Live Photo, for a PC that backs up videos.
    func openLiveVideo(_ id: String) -> FileToSend? {
        guard let asset = assets([id]).first else { return nil }
        let resources = PHAssetResource.assetResources(for: asset)
        guard let video = Self.liveVideo(in: resources) else { return nil }
        let folder = exports.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        let file = folder.appending(path: "video", directoryHint: .notDirectory)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try write(video, to: file)
            return .path(name: Self.name(video, in: resources), path: file.path(percentEncoded: false), folder: nil)
        } catch {
            try? FileManager.default.removeItem(at: folder)
            return nil
        }
    }

    // MARK: Reading in parts

    /// What `id` is now, or nil when this app doesn't see it (any more).
    func version(_ id: String) -> PhotoReads.Version? {
        assets([id]).first.map { PhotoReads.Version(changed: Self.changed($0)) }
    }

    /// The same file as `open` gives, to be read in parts for as long as it's kept: a video on this
    /// iPhone where Photos has it, anything else as a copy, from iCloud when it's only there.
    func openToRead(_ id: String, stop: PhotoReads.Stop) throws -> PhotoReads.File {
        guard let asset = assets([id]).first else { throw ReadFailure.Failed(reason: "it's gone") }
        let resources = PHAssetResource.assetResources(for: asset)
        guard let resource = Self.original(asset, in: resources) else { throw ReadFailure.Failed(reason: "it has no file") }
        let name = Self.name(resource, in: resources)
        if asset.mediaType == .video, let video = Self.videoInPhotos(asset, resource) {
            return .init(name: name, path: video.url.path(percentEncoded: false), access: video)
        }
        let folder = exports.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        let file = folder.appending(path: "original", directoryHint: .notDirectory)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try Self.copy(resource, to: file, stop: stop)
            // The PC takes it for another video when this differs, should it be fetched once more.
            let changed = Self.changed(asset) ?? asset.creationDate ?? .distantPast
            try FileManager.default.setAttributes([.modificationDate: changed], ofItemAtPath: file.path(percentEncoded: false))
            return .init(name: name, path: file.path(percentEncoded: false), copy: folder)
        } catch {
            try? FileManager.default.removeItem(at: folder)
            throw ReadFailure.Failed(reason: "\((error as NSError).domain) \((error as NSError).code)")
        }
    }

    /// Photos changes this date for more than edits, so only for one that has some.
    private static func changed(_ asset: PHAsset) -> Date? { asset.hasAdjustments ? asset.modificationDate : nil }

    /// The video's file in Photos' own folder, if that's what `resource` is and it's on this iPhone.
    private static func videoInPhotos(_ asset: PHAsset, _ resource: PHAssetResource) -> AVURLAsset? {
        let options = PHVideoRequestOptions()
        // A slow-motion video as it's played is no file but a list of cuts: `photos.get` sends the original.
        options.version = resource.type == .fullSizeVideo ? .current : .original
        options.deliveryMode = .highQualityFormat
        options.isNetworkAccessAllowed = false
        let done = DispatchSemaphore(value: 0)
        let found = Mutex<AVURLAsset?>(nil)
        let request = PHImageManager.default().requestAVAsset(forVideo: asset, options: options) { video, _, _ in
            found.withLock { $0 = video as? AVURLAsset }
            done.signal()
        }
        guard done.wait(timeout: .now() + 20) == .success else {
            PHImageManager.default().cancelImageRequest(request)
            return nil
        }
        guard let video = found.withLock({ $0 }), video.url.isFileURL, let file = try? FileHandle(forReadingFrom: video.url) else { return nil }
        defer { try? file.close() }
        guard let length = try? file.seekToEnd(), length > 0 else { return nil }
        // While the original is only in iCloud, Photos may have a smaller one here.
        let size = Self.size(resource)
        return size == 0 || size == length ? video : nil
    }

    private static func copy(_ resource: PHAssetResource, to file: URL, stop: PhotoReads.Stop) throws {
        guard !stop.isStopped else { throw CancellationError() }
        try Data().write(to: file)
        let writing = try FileHandle(forWritingTo: file)
        defer { try? writing.close() }
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        let done = DispatchSemaphore(value: 0)
        // What came first counts: Photos may or may not say that a request it was told to end ended.
        let ended = Mutex<(any Error)??>(nil)
        let end: @Sendable ((any Error)?) -> Void = { error in
            ended.withLock { if $0 == nil { $0 = .some(error) } }
            done.signal()
        }
        let request = PHAssetResourceManager.default().requestData(for: resource, options: options) { part in
            guard ended.withLock({ $0 == nil }) else { return }
            do { try writing.write(contentsOf: part) } catch { end(error) }
        } completionHandler: { end($0) }
        stop.then { end(CancellationError()) }
        done.wait()
        if case let .some(.some(error)) = ended.withLock({ $0 }) {
            PHAssetResourceManager.default().cancelDataRequest(request)
            throw error
        }
    }

    /// The core sent the original at `path`, or gave up on it: a backup of a large library
    /// would fill the iPhone otherwise.
    func isDone(_ path: String) {
        let folder = URL(filePath: path, directoryHint: .notDirectory).deletingLastPathComponent()
        guard folder.deletingLastPathComponent().standardizedFileURL == exports.standardizedFileURL else { return }
        try? FileManager.default.removeItem(at: folder)
    }

    /// Takes away originals from before `time`: nothing sends those any more once the app
    /// started anew.
    func clearExports(before time: Date) {
        let folders = (try? FileManager.default.contentsOfDirectory(at: exports, includingPropertiesForKeys: [.creationDateKey])) ?? []
        for folder in folders {
            let created = (try? folder.resourceValues(forKeys: [.creationDateKey]))?.creationDate ?? .distantPast
            if created < time { try? FileManager.default.removeItem(at: folder) }
        }
    }

    private static func original(_ asset: PHAsset, in resources: [PHAssetResource]) -> PHAssetResource? {
        let wanted: [PHAssetResourceType] = asset.mediaType == .video ? [.fullSizeVideo, .video] : [.fullSizePhoto, .photo]
        return wanted.lazy.compactMap { type in resources.first { $0.type == type } }.first ?? resources.first
    }

    /// A Live Photo's video, with the photo's edits when it has some.
    private static func liveVideo(in resources: [PHAssetResource]) -> PHAssetResource? {
        resources.first { $0.type == .fullSizePairedVideo } ?? resources.first { $0.type == .pairedVideo }
    }

    private static func name(_ resource: PHAssetResource, in resources: [PHAssetResource]) -> String {
        let own = resources.first { $0.type == .photo || $0.type == .video }?.originalFilename
        return name(resource.originalFilename, isEdited: [.fullSizePhoto, .fullSizeVideo, .fullSizePairedVideo].contains(resource.type), own: own)
    }

    /// An edited photo's file is called "FullSizeRender.jpeg": it keeps the photo's own name.
    static func name(_ file: String, isEdited: Bool, own: String?) -> String {
        guard isEdited, let own else { return file }
        return (own as NSString).deletingPathExtension + "." + (file as NSString).pathExtension
    }

    private func write(_ resource: PHAssetResource, to file: URL) throws {
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        let fetched = fetched
        options.progressHandler = { fetched($0) }
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var failure: (any Error)?
        PHAssetResourceManager.default().writeData(for: resource, toFile: file, options: options) { error in
            failure = error
            done.signal()
        }
        guard done.wait(timeout: .now() + Self.exportLimit) == .success else { throw CocoaError(.fileReadUnknown) }
        if let failure { throw failure }
    }

    /// An upright JPEG of the picture at full size, with its date and place.
    static func convert(_ file: URL, to jpeg: URL) -> Bool {
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int,
              let picture = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                  kCGImageSourceCreateThumbnailFromImageAlways: true,
                  kCGImageSourceCreateThumbnailWithTransform: true,
                  kCGImageSourceThumbnailMaxPixelSize: max(width, height),
              ] as CFDictionary),
              let target = CGImageDestinationCreateWithURL(jpeg as CFURL, UTType.jpeg.identifier as CFString, 1, nil)
        else { return false }
        var kept = properties
        kept[kCGImagePropertyOrientation] = 1
        if var tiff = kept[kCGImagePropertyTIFFDictionary] as? [CFString: Any] {
            tiff[kCGImagePropertyTIFFOrientation] = 1
            kept[kCGImagePropertyTIFFDictionary] = tiff
        }
        kept[kCGImageDestinationLossyCompressionQuality] = 0.9
        CGImageDestinationAddImage(target, picture, kept as CFDictionary)
        return CGImageDestinationFinalize(target)
    }

    // MARK: Deleting

    /// iOS asks on the iPhone each time, so nothing is gone yet when this returns. What the
    /// user agrees to goes to Recently Deleted.
    func askToDelete(_ ids: [String]) {
        let assets = assets(Array(ids.prefix(Self.batch)))
        guard !assets.isEmpty else { return }
        nonisolated(unsafe) let deleted = assets as NSArray
        PHPhotoLibrary.shared().performChanges({ PHAssetChangeRequest.deleteAssets(deleted) }, completionHandler: nil)
    }

    private static func all<Thing: AnyObject>(_ result: PHFetchResult<Thing>) -> [Thing] {
        result.objects(at: IndexSet(integersIn: 0..<result.count))
    }

    private func assets(_ ids: [String]) -> [PHAsset] {
        Self.all(PHAsset.fetchAssets(withLocalIdentifiers: ids.map(Self.localIdentifier), options: nil))
    }

    // MARK: New ones

    /// Photos taken after `date`, the newest `limit`, for the PC to offer at once.
    func new(since date: Date, limit: Int) -> [Photo] {
        let options = PHFetchOptions()
        options.predicate = NSPredicate(format: "creationDate > %@ AND mediaType == %d", date as NSDate, PHAssetMediaType.image.rawValue)
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        options.fetchLimit = limit
        return Self.all(PHAsset.fetchAssets(with: options)).reversed().compactMap { asset in
            guard let preview = Self.jpeg(asset, side: Self.previewSide, limit: Self.previewLimit) else { return nil }
            let resources = PHAssetResource.assetResources(for: asset)
            let resource = Self.original(asset, in: resources)
            return Photo(
                id: Self.id(asset.localIdentifier), name: resource.map { Self.name($0, in: resources) } ?? "IMG", size: Self.size(resource),
                taken: Self.date(asset) / 1000, screenshot: asset.mediaSubtypes.contains(.photoScreenshot), thumb: preview
            )
        }
    }
}

/// Tells when the photo library changed: once for a burst of changes.
final class PhotoChanges: NSObject, PHPhotoLibraryChangeObserver, Sendable {
    private let changed: @Sendable () -> Void

    init(changed: @escaping @Sendable () -> Void) {
        self.changed = changed
        super.init()
        PHPhotoLibrary.shared().register(self)
    }

    deinit {
        PHPhotoLibrary.shared().unregisterChangeObserver(self)
    }

    func photoLibraryDidChange(_ change: PHChange) {
        changed()
    }
}
