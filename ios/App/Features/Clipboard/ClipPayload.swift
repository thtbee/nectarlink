// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import ImageIO
import NectarlinkCore
import UniformTypeIdentifiers

/// What the paste button handed over, as a PC's clipboard takes it.
enum ClipPayload: Equatable, Sendable {
    case text(String, html: String?, rtf: String?)
    /// `mime` is `image/png` or `image/jpeg`: a PC's clipboard takes no others.
    case picture(mime: String, data: Data)

    /// The types the paste button takes, the best first.
    static let types: [UTType] = [.png, .jpeg, .image, .url, .rtf, .html, .plainText]

    /// Reads what's on the clipboard: its text with its looks, or else its picture. Nil for
    /// something that's neither.
    @MainActor
    static func read(_ providers: [NSItemProvider]) async -> ClipPayload? {
        for provider in providers {
            // A link copied in Safari is a URL and its text; a picture copied on a web page has no text.
            if let text = await text(from: provider) {
                return .text(text, html: await string(provider, .html), rtf: await string(provider, .rtf))
            }
            if let picture = await picture(from: provider) { return picture }
        }
        return nil
    }

    @MainActor
    private static func text(from provider: NSItemProvider) async -> String? {
        if provider.canLoadObject(ofClass: String.self),
           let text = await object(provider, String.self), !text.isEmpty { return text }
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier),
           !provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier),
           let url = await object(provider, URL.self) { return url.absoluteString }
        return nil
    }

    @MainActor
    private static func picture(from provider: NSItemProvider) async -> ClipPayload? {
        for (type, mime) in [(UTType.png, "image/png"), (.jpeg, "image/jpeg")]
        where provider.hasItemConformingToTypeIdentifier(type.identifier) {
            if let data = await data(provider, type), !data.isEmpty { return .picture(mime: mime, data: data) }
        }
        guard provider.hasItemConformingToTypeIdentifier(UTType.image.identifier),
              let data = await data(provider, .image), let jpeg = await jpeg(from: data) else { return nil }
        return .picture(mime: "image/jpeg", data: jpeg)
    }

    /// HEIC, WebP and the like as JPEG, upright.
    @concurrent
    private static func jpeg(from data: Data) async -> Data? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let options = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 8192,
        ] as CFDictionary
        let out = NSMutableData()
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options),
              let target = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(target, image, [kCGImageDestinationLossyCompressionQuality: 0.92] as CFDictionary)
        return CGImageDestinationFinalize(target) ? out as Data : nil
    }

    @MainActor
    private static func object<T: _ObjectiveCBridgeable & Sendable>(_ provider: NSItemProvider, _ type: T.Type) async -> T?
    where T._ObjectiveCType: NSItemProviderReading {
        await withCheckedContinuation { done in
            _ = provider.loadObject(ofClass: type) { value, _ in done.resume(returning: value) }
        }
    }

    @MainActor
    private static func string(_ provider: NSItemProvider, _ type: UTType) async -> String? {
        guard provider.hasItemConformingToTypeIdentifier(type.identifier), let data = await data(provider, type) else { return nil }
        return String(data: data, encoding: .utf8) ?? String(data: data, encoding: .utf16)
    }

    @MainActor
    private static func data(_ provider: NSItemProvider, _ type: UTType) async -> Data? {
        await withCheckedContinuation { done in
            _ = provider.loadDataRepresentation(for: type) { data, _ in done.resume(returning: data) }
        }
    }
}

extension AppModel {
    /// Puts what was pasted on a PC's clipboard, or in line for it. Says how it went, in words;
    /// nil when it failed, which is said elsewhere.
    func sendClip(_ providers: [NSItemProvider], to pc: PC) async -> String? {
        guard let clip = await ClipPayload.read(providers) else {
            lastError = Problem(String(localized: "clip.nothing", defaultValue: "There's no text or picture to send on the clipboard."))
            return nil
        }
        let id = pc.id
        let sent: Void? = await perform(pc: id) { node in
            switch clip {
            case let .text(text, html, rtf): try await node.sendClipboardRich(id: id, text: text, html: html, rtf: rtf)
            case let .picture(mime, data): try await node.sendClipboardImage(id: id, mime: mime, bytes: data)
            }
        }
        guard sent != nil else { return nil }
        return self.pc(id)?.isConnected == true
            ? String(localized: "clip.sent", defaultValue: "Sent to \(pc.name).")
            : String(localized: "clip.waits", defaultValue: "It goes when \(pc.name) is back.")
    }
}
