// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

/// What plays on a PC, a card to swipe for each player, the playing one first.
struct NowPlaying: View {
    let pc: PC
    /// On Home: no slider for the track.
    var isCompact = false

    var body: some View {
        let players = PlayerCards.unique(pc.players)
        ScrollView(.horizontal) {
            HStack(alignment: .top, spacing: NLSpace.gutter) {
                ForEach(players) { item in
                    PlayerCard(pc: pc, player: item.player, isCompact: isCompact)
                        .containerRelativeFrame(.horizontal) { width, _ in players.count > 1 ? width * 0.92 : width }
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.viewAligned)
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .scrollClipDisabled()
    }
}

private struct PlayerCard: View {
    let pc: PC
    let player: MediaPlayer
    let isCompact: Bool

    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme
    @State private var saidAt = Date.now
    @State private var seeking: Double?
    @State private var art: Image?
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .body) private var artSize: CGFloat = 56

    var body: some View {
        NLCard {
            // The largest text has the whole width for the words, under the cover.
            let isLarge = typeSize.isAccessibilitySize
            (isLarge ? AnyLayout(VStackLayout(alignment: .leading, spacing: NLSpace.sm)) : AnyLayout(HStackLayout(spacing: NLSpace.sm))) {
                cover
                VStack(alignment: .leading, spacing: 2) {
                    NLText(player.title ?? player.app, .headline, isName: true).lineLimit(isLarge ? 5 : 2)
                    if let artist = player.artist, !artist.isEmpty {
                        NLText(artist, .callout, isName: true).foregroundStyle(ink.secondary).lineLimit(isLarge ? 3 : 1)
                    }
                    NLText(String(localized: "playing.where", defaultValue: "\(player.app) on \(pc.name)"), .footnote, isName: true)
                        .foregroundStyle(ink.secondary)
                        .lineLimit(isLarge ? 3 : 1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
                if isCompact {
                    HStack(spacing: NLSpace.sm) {
                        playButton
                        if can(.next) { button(.next, .next, Self.nextLabel) }
                    }
                }
            }
            if !isCompact {
                position
                HStack(spacing: NLSpace.lg) {
                    button(.previous, .previous, String(localized: "playing.previous", defaultValue: "Previous")).disabled(!can(.previous))
                    playButton
                    button(.next, .next, Self.nextLabel).disabled(!can(.next))
                }
                .frame(maxWidth: .infinity)
                .environment(\.layoutDirection, .leftToRight)
            }
        }
        .onChange(of: TrackKey(player)) { saidAt = .now }
        .task(id: player.artKey) { await loadArt() }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("playing")
    }

    /// Something the PC said anew about where the track is.
    private struct TrackKey: Equatable {
        let title: String?
        let playing: Bool
        let position: UInt64?

        init(_ player: MediaPlayer) {
            title = player.title
            playing = player.playing
            position = player.position
        }
    }

    private var ink: NLInk { theme.ink(.card) }
    private static var nextLabel: String { String(localized: "playing.next", defaultValue: "Next") }

    private func can(_ action: MediaAction) -> Bool { player.actions.contains(action) }

    private var cover: some View {
        let shape = RoundedRectangle(cornerRadius: min(theme.shape.tile, 12), style: .continuous)
        return ZStack {
            shape.fill(ink.tile)
            if let art {
                art.resizable().scaledToFill()
            } else {
                NLIconView(.music, .large).foregroundStyle(ink.onTile)
            }
        }
        .frame(width: min(artSize, 80), height: min(artSize, 80))
        .clipShape(shape)
        .accessibilityHidden(true)
    }

    private var playButton: some View {
        let isPlaying = player.playing
        return button(
            isPlaying ? .pause : .play, isPlaying ? .pause : .play,
            isPlaying ? String(localized: "playing.pause", defaultValue: "Pause") : String(localized: "playing.play", defaultValue: "Play"),
            kind: .secondary
        )
        .disabled(!can(isPlaying ? .pause : .play))
        .accessibilityIdentifier("playing.play")
    }

    private func button(_ action: MediaAction, _ icon: NLIcon, _ label: String, kind: NLButtonKind = .plain) -> some View {
        NLIconButton(icon, label: label, kind: kind) { command(action) }
    }

    @ViewBuilder private var position: some View {
        if let track = TrackPosition(player, saidAt: saidAt) {
            TimelineView(.animation(minimumInterval: 0.5, paused: !track.isPlaying || seeking != nil)) { context in
                let shown = seeking ?? track.at(context.date)
                VStack(spacing: 0) {
                    if can(.seek) {
                        Slider(value: Binding(get: { shown }, set: { seeking = $0 }), in: 0...track.duration) {
                            Text(verbatim: String(localized: "playing.position", defaultValue: "Position in the track"))
                        } onEditingChanged: { isEditing in
                            guard !isEditing, let to = seeking else { return }
                            command(.seek, position: UInt64(to * 1000))
                            seeking = nil
                        }
                        .tint(theme.colors.primary)
                        .accessibilityValue(SlideTimer.text(shown))
                    } else {
                        NLProgressBar(shown / track.duration)
                    }
                    HStack {
                        NLText(SlideTimer.text(shown), .caption)
                        Spacer()
                        NLText(SlideTimer.text(track.duration), .caption)
                    }
                    .monospacedDigit()
                    .foregroundStyle(ink.secondary)
                    .accessibilityHidden(true)
                }
                .environment(\.layoutDirection, .leftToRight)
            }
        }
    }

    private func command(_ action: MediaAction, position: UInt64? = nil) {
        let (id, player) = (pc.id, player.id)
        Task { await model.perform(pc: id) { try await $0.mediaCommand(id: id, player: player, action: action, position: position) } }
    }

    private func loadArt() async {
        guard let data = player.art else {
            art = nil
            return
        }
        let picture = await Task.detached { UIImage(data: data)?.preparingThumbnail(of: CGSize(width: 240, height: 240)) }.value
        if !Task.isCancelled { art = picture.map { Image(uiImage: $0) } }
    }
}
