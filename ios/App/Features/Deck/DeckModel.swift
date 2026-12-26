// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import ImageIO
import NectarlinkCore
import NectarlinkDesign
import Observation
import SwiftUI

/// Pressing a PC's Deck: which tiles are on their way, and what the PC said to them.
@MainActor
@Observable
final class DeckModel {
    typealias Press = @MainActor (String) async throws -> Void
    /// Whether the PC takes input from this iPhone at all, asked after it refused a tile.
    typealias CheckAccess = @MainActor () async -> RemoteAccess

    private(set) var pressing: Set<String> = []
    private(set) var failed: Set<String> = []
    /// The PC runs no commands for this iPhone. Known only once it refused one.
    private(set) var commandsAreOff = false
    /// Goes up with each press, for the tap one feels.
    private(set) var presses = 0

    /// How long a tile says that it didn't work.
    private let failureShows: Duration

    init(failureShows: Duration = .seconds(3)) { self.failureShows = failureShows }

    func state(of tile: DeckTile, live: DeckState?, isConnected: Bool) -> NLTileState {
        if !isConnected { return .unavailable }
        if pressing.contains(tile.id) { return .loading }
        if failed.contains(tile.id) { return .failed }
        if commandsAreOff, tile.runsCommands { return .locked }
        return tile.isOn(live) ? .on : .normal
    }

    func press(_ tile: DeckTile, _ press: Press, access: CheckAccess) async {
        guard pressing.insert(tile.id).inserted else { return }
        presses += 1
        failed.remove(tile.id)
        defer { pressing.remove(tile.id) }
        do {
            try await press(tile.id)
            if tile.runsCommands { commandsAreOff = false }
        } catch NectarlinkError.Denied {
            // Refused for this tile only: the commands are off for this iPhone.
            if tile.runsCommands, await access() == .allowed { commandsAreOff = true }
        } catch is CancellationError {
        } catch {
            fail(tile.id)
        }
    }

    private func fail(_ id: String) {
        failed.insert(id)
        Task { [weak self, failureShows] in
            try? await Task.sleep(for: failureShows)
            self?.failed.remove(id)
        }
    }
}

/// The pictures of every PC's Deck tiles. The PC names one by the hash of its bytes, so the same
/// name is always the same picture.
@MainActor
@Observable
final class DeckPictures {
    static let shared = DeckPictures()

    private(set) var images: [String: Image] = [:]
    @ObservationIgnored private var broken: Set<String> = []

    /// Loads what `layout` names and isn't here yet; drops what no layout on screen names.
    func load(_ layout: DeckLayout?, _ fetch: @escaping @Sendable (String) async -> Data?) async {
        let wanted = Set((layout?.pages ?? []).flatMap(\.tiles).compactMap(\.image))
        if images.count > 200 { images = images.filter { wanted.contains($0.key) } }
        for id in wanted.subtracting(images.keys).subtracting(broken) {
            // Not fetched from the PC yet: the layout comes again when it is.
            guard let png = await fetch(id) else { continue }
            if let picture = await Self.decode(png) {
                images[id] = Image(decorative: picture, scale: 3)
            } else {
                broken.insert(id)
            }
        }
    }

    @concurrent
    nonisolated private static func decode(_ png: Data) async -> CGImage? {
        let options = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: 256,
            kCGImageSourceShouldCacheImmediately: true,
        ] as CFDictionary
        guard let source = CGImageSourceCreateWithData(png as CFData, nil) else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options)
    }
}
