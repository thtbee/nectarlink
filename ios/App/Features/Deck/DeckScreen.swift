// SPDX-License-Identifier: GPL-3.0-or-later

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// The PC's Deck: its pages of tiles, and its volume. Upright or on its side.
struct DeckScreen: View {
    let pcID: String

    @Environment(AppModel.self) private var model
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var deck = DeckModel()
    @State private var session: RemoteSession?
    @State private var page: String?
    @State private var asking: DeckTile?

    var body: some View {
        Group {
            if let pc = model.pc(pcID) {
                content(pc)
                    .task(id: Key(isConnected: pc.isConnected, core: model.node.map(ObjectIdentifier.init))) { await open(pc) }
                    .task(id: PicturesKey(layout: pc.deck, revision: model.deckImageRevision)) { await loadPictures(pc) }
                    .keepsScreenOn(pc.isConnected)
            } else {
                Color.clear
            }
        }
        .nlPage()
        .nlTitle(String(localized: "deck.title", defaultValue: "Deck"))
        .turnsWithPhone()
        // On its side the height is for the tiles.
        .toolbarVisibility(isSideways ? .hidden : .automatic, for: .tabBar)
        .sensoryFeedback(.impact(weight: .medium), trigger: deck.presses)
    }

    private struct Key: Hashable {
        var isConnected: Bool
        var core: ObjectIdentifier?
    }

    private struct PicturesKey: Hashable {
        var layout: DeckLayout?
        var revision: Int
    }

    private var isSideways: Bool { height == .compact }

    @ViewBuilder
    private func content(_ pc: PC) -> some View {
        let pages = pc.deck?.pages.filter { !$0.tiles.isEmpty } ?? []
        if pc.isConnected, session?.access == .denied {
            empty(
                String(localized: "remote.denied_title", defaultValue: "Allow this iPhone on \(pc.name)"),
                String(localized: "remote.denied", defaultValue: "It's asking now. You can also allow it there in NectarLink's Settings, under Control."),
                .locked
            )
        } else if pages.isEmpty {
            if pc.isConnected, !pc.canUse("input.deck") {
                empty(
                    String(localized: "deck.unsupported_title", defaultValue: "No Deck on \(pc.name)"),
                    pc.os == "macos"
                        ? String(localized: "deck.unsupported_mac", defaultValue: "NectarLink on a Mac has no Deck.")
                        : String(localized: "deck.unsupported", defaultValue: "Update NectarLink on \(pc.name) to use Deck."),
                    .deck
                )
            } else {
                VStack(spacing: 0) {
                    if !pc.isConnected { PCOfflineNotice(pc: pc).padding(.horizontal, NLSpace.page) }
                    empty(
                        String(localized: "deck.empty_title", defaultValue: "No tiles yet"),
                        String(localized: "deck.empty", defaultValue: "Set up your Deck on the PC."),
                        .deck
                    )
                }
            }
        } else if isSideways {
            HStack(alignment: .top, spacing: NLSpace.md) {
                ScrollView { VStack(alignment: .leading, spacing: NLSpace.sm) { side(pc, pages) } }
                    .frame(width: 240)
                    .scrollIndicators(.hidden)
                tiles(pc, pages)
            }
            .padding(.horizontal, NLSpace.page)
        } else {
            VStack(alignment: .leading, spacing: NLSpace.sm) {
                side(pc, pages)
                tiles(pc, pages)
            }
            .padding(.horizontal, NLSpace.page)
        }
    }

    private func empty(_ title: String, _ message: String, _ icon: NLIcon) -> some View {
        ScrollView { NLEmpty(title, message: message, icon: icon) }.scrollBounceBehavior(.basedOnSize)
    }

    /// Over the tiles, or beside them when the iPhone lies on its side.
    @ViewBuilder
    private func side(_ pc: PC, _ pages: [DeckPage]) -> some View {
        if !pc.isConnected {
            PCOfflineNotice(pc: pc)
        } else if deck.commandsAreOff {
            NLNotice(
                String(localized: "deck.commands_off", defaultValue: "Turn on commands for this iPhone on \(pc.name)."),
                kind: .warning
            )
            .accessibilityIdentifier("deck.commands_off")
        }
        if pc.isConnected, pc.canUse("media.pc_audio"), pc.deckState != nil {
            VStack(spacing: 0) { VolumeRow(pc: pc) }.nlCardBackground()
        }
        if pages.count > 1 { pagePicker(pages) }
    }

    @ViewBuilder
    private func pagePicker(_ pages: [DeckPage]) -> some View {
        if isSideways {
            VStack(alignment: .leading, spacing: NLSpace.xxs) { chips(pages) }
        } else {
            ScrollView(.horizontal) { HStack(spacing: NLSpace.xs) { chips(pages) } }
                .scrollIndicators(.hidden)
                .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        }
    }

    private func chips(_ pages: [DeckPage]) -> some View {
        ForEach(pages, id: \.id) { item in
            ChoiceChip(item.shownName, isChosen: item.id == shownPage(pages), isName: true) {
                withAnimation(NLMotion.standard.animation(reduced: reduceMotion)) { page = item.id }
            }
        }
    }

    private func shownPage(_ pages: [DeckPage]) -> String? {
        pages.first { $0.id == page }?.id ?? pages.first?.id
    }

    private func tiles(_ pc: PC, _ pages: [DeckPage]) -> some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: NLSpace.md) {
                ForEach(pages, id: \.id) { page in
                    ScrollView {
                        NLTileGrid(minimum: isSideways ? 120 : 100) {
                            ForEach(page.tiles, id: \.id) { tile($0, pc) }
                        }
                        .padding(.vertical, NLSpace.xxs)
                        .padding(.bottom, NLSpace.lg)
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .containerRelativeFrame(.horizontal)
                    .id(page.id)
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.viewAligned(limitBehavior: .always))
        // Between two pages and while the iPhone turns there is none in place: that's no page to go
        // to. Taking it for one, the view would scroll back, find none again, and never come to rest.
        .scrollPosition(id: Binding(get: { shownPage(pages) }, set: { id in
            if let id, id != shownPage(pages) { page = id }
        }))
        .scrollIndicators(.hidden)
        .scrollDisabled(pages.count < 2)
        .nlConfirm(
            asking?.power == .restart
                ? String(localized: "pc.restart_ask", defaultValue: "Restart \(pc.name)?")
                : String(localized: "pc.shut_down_ask", defaultValue: "Shut down \(pc.name)?"),
            message: String(localized: "pc.power_ask", defaultValue: "Save your work there first."),
            button: asking?.power == .restart
                ? String(localized: "pc.restart", defaultValue: "Restart")
                : String(localized: "pc.shut_down", defaultValue: "Shut down"),
            isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } })
        ) {
            if let tile = asking { press(tile, pc) }
        }
    }

    @ViewBuilder
    private func tile(_ tile: DeckTile, _ pc: PC) -> some View {
        let state = deck.state(of: tile, live: pc.deckState, isConnected: pc.isConnected)
        let press = {
            if tile.power != nil { asking = tile } else { self.press(tile, pc) }
        }
        let live = pc.isConnected ? tile.liveText(pc.deckState) : nil
        Group {
            if let picture = tile.image.flatMap({ DeckPictures.shared.images[$0] }) {
                NLTile(tile.shownLabel, subtitle: live, picture: picture, state: state, action: press)
            } else {
                NLTile(tile.shownLabel, subtitle: live, icon: tile.shownIcon(pc.isConnected ? pc.deckState : nil), state: state, action: press)
            }
        }
        .accessibilityIdentifier("deck.tile.\(tile.id)")
    }

    private func press(_ tile: DeckTile, _ pc: PC) {
        let (model, id) = (model, pc.id)
        Task {
            await deck.press(tile) { tile in
                try await model.attempt { try await $0.deckPress(id: id, tile: tile) }
            } access: {
                do {
                    try await model.attempt { try await $0.remoteCheck(id: id) }
                    return .allowed
                } catch {
                    let access = RemoteAccess(error)
                    // Off for this iPhone altogether: the page says so, and waits for it.
                    if access == .denied { session?.refused(access) }
                    return access
                }
            }
        }
    }

    private func open(_ pc: PC) async {
        guard pc.isConnected, let node = model.node else {
            session = nil
            return
        }
        let session = RemoteSession(pcID: pc.id, node: node)
        self.session = session
        await session.watchAccess()
    }

    private func loadPictures(_ pc: PC) async {
        let (model, id) = (model, pc.id)
        await DeckPictures.shared.load(pc.deck) { image in
            try? await model.attempt { try $0.deckImage(id: id, image: image) }
        }
    }
}

/// One of a few things to pick, as a chip.
struct ChoiceChip: View {
    let title: String
    let isChosen: Bool
    let isName: Bool
    let action: () -> Void
    @Environment(\.nlTheme) private var theme

    init(_ title: String, isChosen: Bool, isName: Bool = false, action: @escaping () -> Void) {
        self.title = title
        self.isChosen = isChosen
        self.isName = isName
        self.action = action
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: min(theme.shape.button, 100), style: .continuous)
        Button(action: action) {
            NLText(title, .callout, isName: isName)
                .foregroundStyle(isChosen ? theme.colors.onPrimary : theme.colors.text)
                .padding(.horizontal, NLSpace.md - 2)
                .frame(minHeight: 36)
                .background { shape.fill(isChosen ? theme.colors.primary : theme.colors.card) }
                .overlay { if !isChosen { shape.strokeBorder(theme.colors.line, lineWidth: 1) } }
                .frame(minHeight: NLSpace.target)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
        .nlAnimation(.snappy, value: isChosen)
    }
}
