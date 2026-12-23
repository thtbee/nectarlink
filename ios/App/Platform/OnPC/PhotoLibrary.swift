// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import ImageIO
import NectarlinkCore
import Photos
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
        if let before {
            let end = Date(timeIntervalSince1970: Double(before + 1) / 1000)
            options.predicate = NSPredicate(format: "creationDate < %@", end as NSDate)
        }
        let assets: PHFetchResult<PHAsset>
        if let album {
            let found = PHAssetCollection.fetchAssetCollections(withLocalIdentifiers: [Self.localIdentifier(album)], options: nil)
            guard let collection = found.firstObject else { throw ReadFailure.Failed(reason: "no such album") }
            assets = PHAsset.fetchAssets(in: collection, options: options)
        } else {
            assets = PHAsset.fetchAssets(with: options)
        }
        let dated = (0..<assets.count).lazy.map { index in
            let asset = assets.object(at: index)
            return (id: Self.id(asset.localIdentifier), date: Self.date(asset), asset: asset)
        }
        return Self.page(dated, before: before, beforeID: beforeID, limit: limit) { ($0.id, $0.date) }
            .map { Self.item($0.asset, id: $0.id, date: $0.date) }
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

    private static func date(_ asset: PHAsset) -> Int64 {
        Int64(((asset.creationDate ?? asset.modificationDate)?.timeIntervalSince1970 ?? 0) * 1000)
    }

    private static func item(_ asset: PHAsset, id: String, date: Int64) -> PhotoItem {
        let resource = original(asset)
        return PhotoItem(
            id: id, name: resource?.originalFilename ?? "IMG", date: date, size: size(resource), width: UInt32(asset.pixelWidth), height: UInt32(asset.pixelHeight),
            duration: asset.mediaType == .video ? UInt32(asset.duration * 1000) : nil, album: nil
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
        guard let asset = assets([id]).first, let resource = Self.original(asset) else { return nil }
        let folder = exports.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        let file = folder.appending(path: "original", directoryHint: .notDirectory)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try Self.write(resource, to: file)
            let name = Self.name(resource)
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

    /// Takes away originals that were sent. The core never says when it's done with one, and
    /// none takes longer than a day.
    func clearExports(olderThan age: TimeInterval = 24 * 3600, now: Date = .now) {
        let folders = (try? FileManager.default.contentsOfDirectory(at: exports, includingPropertiesForKeys: [.creationDateKey])) ?? []
        for folder in folders {
            let created = (try? folder.resourceValues(forKeys: [.creationDateKey]))?.creationDate ?? .distantPast
            if now.timeIntervalSince(created) > age { try? FileManager.default.removeItem(at: folder) }
        }
    }

    private static func original(_ asset: PHAsset) -> PHAssetResource? {
        let resources = PHAssetResource.assetResources(for: asset)
        let wanted: [PHAssetResourceType] = asset.mediaType == .video ? [.fullSizeVideo, .video] : [.fullSizePhoto, .photo]
        return wanted.lazy.compactMap { type in resources.first { $0.type == type } }.first ?? resources.first
    }

    /// An edited photo's file is called "FullSizeRender.jpeg": it keeps the photo's own name.
    private static func name(_ resource: PHAssetResource) -> String {
        guard resource.type == .fullSizePhoto || resource.type == .fullSizeVideo else { return resource.originalFilename }
        let asset = PHAsset.fetchAssets(withLocalIdentifiers: [resource.assetLocalIdentifier], options: nil).firstObject
        let own = asset.map(PHAssetResource.assetResources)?.first { $0.type == .photo || $0.type == .video }?.originalFilename
        guard let own else { return resource.originalFilename }
        return (own as NSString).deletingPathExtension + "." + (resource.originalFilename as NSString).pathExtension
    }

    private static func write(_ resource: PHAssetResource, to file: URL) throws {
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        let done = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var failure: (any Error)?
        PHAssetResourceManager.default().writeData(for: resource, toFile: file, options: options) { error in
            failure = error
            done.signal()
        }
        guard done.wait(timeout: .now() + exportLimit) == .success else { throw CocoaError(.fileReadUnknown) }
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
            let resource = Self.original(asset)
            return Photo(
                id: Self.id(asset.localIdentifier), name: resource.map(Self.name) ?? "IMG", size: Self.size(resource),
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
