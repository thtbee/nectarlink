// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import GameController
import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

/// A PC's screen on the iPhone, to look at and to touch. Upright the touchpad is under it; with
/// the iPhone on its side the picture has the height and the buttons stand beside it.
struct PCScreenView: View {
    let request: ScreenRequest

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nlTheme) private var theme
    @Environment(\.scenePhase) private var phase
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.layoutDirection) private var direction
    @AppStorage("screen.height") private var sharpness = ScreenQuality.usual.height
    @AppStorage("screen.rate") private var smoothness = ScreenQuality.usual.rate
    @AppStorage("screen.sound") private var wantsSound = false
    @AppStorage(RemoteSettings.speedKey) private var speed = RemoteSettings.speedDefault
    @AppStorage("screen.knows_pointer") private var knowsPointer = false
    @AppStorage("screen.knows_swipe") private var knowsSwipe = false
    @State private var screen: PcScreenModel?
    @State private var session: RemoteSession?
    @State private var sound = PCSound()
    @State private var pad = Gamepad()
    @State private var deck = DeckModel()
    @State private var setup = ScreenSetup()
    @State private var link = PictureGlass.Link()
    @State private var isTyping = false
    @State private var hidesControls = false
    @State private var picks: Pick?
    @State private var asking: DeckTile?
    @State private var message: NLMessage?

    private enum Pick: Identifiable {
        case source, quality, buttons
        var id: Self { self }
    }

    private struct RunKey: Hashable {
        var isConnected: Bool
        var isOnScreen: Bool
        var core: ObjectIdentifier?
    }

    private struct TouchKey: Hashable {
        var isNear: Bool
        var core: ObjectIdentifier?
    }

    var body: some View {
        let pc = model.pc(request.pc)
        Group {
            if let pc, let screen { content(pc, screen) } else { Color.black.ignoresSafeArea() }
        }
        .background { (isSideways ? Color.black : theme.colors.page).ignoresSafeArea() }
        .statusBarHidden(isSideways)
        .persistentSystemOverlays(isSideways ? .hidden : .automatic)
        .turnsWithPhone()
        .keepsScreenOn(screen?.isShowing == true)
        .nlToast($message)
        .onAppear { open() }
        .onDisappear { close() }
        .onChange(of: setup) { setup.save(request.pc) }
        .onChange(of: session?.access) { _, access in
            // The picture goes on; only what one does here isn't taken.
            if access == .denied, let pc { message = NLMessage(String(localized: "remote.denied_title", defaultValue: "Allow this iPhone on \(pc.name)"), isError: true) }
        }
        .task(id: RunKey(isConnected: pc?.isConnected == true, isOnScreen: phase != .background, core: model.node.map(ObjectIdentifier.init))) {
            await run()
        }
        .task(id: TouchKey(isNear: screen?.isNear == true, core: model.node.map(ObjectIdentifier.init))) { await control() }
        .onChange(of: screen?.isAway) { _, isAway in
            guard isAway == true else { return }
            // What goes with the picture goes with it.
            sound.stop()
            isTyping = false
            if picks == .source { picks = nil }
        }
        .sheet(item: $picks) { sheet($0) }
        .nlConfirm(
            asking?.power == .restart
                ? String(localized: "pc.restart_ask", defaultValue: "Restart \(pc?.name ?? "")?")
                : String(localized: "pc.shut_down_ask", defaultValue: "Shut down \(pc?.name ?? "")?"),
            message: String(localized: "pc.power_ask", defaultValue: "Save your work there first."),
            button: asking?.power == .restart
                ? String(localized: "pc.restart", defaultValue: "Restart")
                : String(localized: "pc.shut_down", defaultValue: "Shut down"),
            isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } })
        ) { if let tile = asking { press(tile) } }
    }

    private var isSideways: Bool { height == .compact }

    // MARK: Opening and running

    private func open() {
        guard screen == nil else { return }
        let quality = ScreenQuality(height: sharpness, rate: smoothness)
        let screen = PcScreenModel(pcID: request.pc, source: request.source, quality: quality)
        self.screen = screen
        setup = ScreenSetup.load(request.pc)
        let (video, sound) = (screen.video, sound)
        let id = request.pc
        model.bridge.setStream { event in
            if case let .pcAudioFrame(device, sampleRate, channels, pcm) = event {
                if device == id, !video.isPaused { sound.take(sampleRate: sampleRate, channels: channels, pcm: pcm) }
            } else {
                video.take(event)
            }
        }
        sound.onUnplugged {
            // What came through the headphones isn't played out loud without asking.
            wantsSound = false
            screen.setSound(false)
            sound.stop()
        }
        pad.adoptController()
    }

    private func close() {
        model.bridge.setStream(nil)
        sound.stop()
        pad.letGoOfController()
    }

    private func run() async {
        guard phase != .background, let screen, let node = model.node, let pc = model.pc(request.pc), pc.isConnected else { return }
        screen.prepare(sound: wantsSound && sendsSound)
        await screen.run(node)
        sound.stop()
    }

    /// Touch and keys, as long as the PC's picture may come.
    private func control() async {
        guard screen?.isNear == true, let node = model.node else {
            session = nil
            return
        }
        let session = RemoteSession(pcID: request.pc, node: node)
        self.session = session
        await session.watchAccess()
    }

    private var sendsSound: Bool { model.pc(request.pc)?.offers("mirror.capture.sound") == true }

    // MARK: Layout

    @ViewBuilder
    private func content(_ pc: PC, _ screen: PcScreenModel) -> some View {
        GeometryReader { space in
            let place = Place(space.size, safe: space.safeAreaInsets, aspect: screen.aspect, isSideways: isSideways, isTyping: isTyping, isBare: hidesControls)
            ZStack(alignment: .topLeading) {
                glass(pc, screen)
                    .frame(width: place.picture.width, height: place.picture.height)
                    .clipShape(RoundedRectangle(cornerRadius: isSideways ? 0 : min(theme.shape.card, 20), style: .continuous))
                    .offset(x: place.picture.minX, y: place.picture.minY)
                if isSideways { sideways(pc, screen, place) } else { upright(pc, screen, place) }
            }
            // Offsets count from the left in every language: the picture is the PC's.
            .environment(\.layoutDirection, .leftToRight)
        }
        .ignoresSafeArea(.container, edges: isSideways ? .all : [])
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidConnect)) { _ in pad.adoptController() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidDisconnect)) { _ in pad.adoptController() }
        .onReceive(NotificationCenter.default.publisher(for: .GCControllerDidBecomeCurrent)) { _ in pad.adoptController() }
        .task(id: pad.attached != nil && screen.takesInput && pc.canUse("input.gamepad")) {
            // A controller attached to the iPhone plays what's on the picture.
            guard pad.attached != nil, screen.takesInput, pc.canUse("input.gamepad"), let node = model.node else { return }
            await pad.run(node, pc: pc.id)
        }
    }

    /// Where the picture is. The rest goes around it.
    private struct Place {
        /// Room for a column of buttons beside the picture.
        static let rail: CGFloat = 52
        static let bar: CGFloat = 52

        let picture: CGRect
        let side: CGFloat

        init(_ size: CGSize, safe: EdgeInsets, aspect: Double, isSideways: Bool, isTyping: Bool, isBare: Bool) {
            if isSideways {
                side = max(safe.leading, safe.trailing, 8)
                let edge = isBare || isTyping ? 0 : side + Self.rail
                picture = CGRect(x: edge, y: 0, width: max(size.width - 2 * edge, 1), height: max(size.height - (isTyping ? Self.bar + 8 : 0), 1))
            } else {
                side = NLSpace.page
                let width = max(size.width - 2 * NLSpace.page, 1)
                let height = min(width / max(aspect, 0.1), size.height * (isTyping ? 0.4 : 0.5))
                picture = CGRect(x: NLSpace.page, y: Self.bar + NLSpace.xs, width: width, height: max(height, 1))
            }
        }
    }

    private func upright(_ pc: PC, _ screen: PcScreenModel, _ place: Place) -> some View {
        VStack(spacing: NLSpace.sm) {
            top(pc, screen).frame(height: Place.bar)
            Color.clear.frame(height: place.picture.height - NLSpace.xs).allowsHitTesting(false)
            if screen.source.takesInput {
                if isTyping {
                    KeyboardPage(pc: pc, session: screen.takesInput ? session : nil) { isTyping = false }
                } else {
                    ScrollView(.horizontal) {
                        HStack(spacing: NLSpace.xs) { buttons(pc, screen) }
                    }
                    .scrollIndicators(.hidden)
                    .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
                    if setup.hasTouchpad {
                        Pad(pc: pc, session: screen.takesInput ? session : nil, showsHint: false).disabled(!screen.takesInput)
                    } else {
                        Spacer(minLength: 0)
                    }
                }
            } else {
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, NLSpace.page)
        .padding(.bottom, NLSpace.xs)
        .environment(\.nlSurface, .page)
    }

    private func top(_ pc: PC, _ screen: PcScreenModel) -> some View {
        HStack(spacing: NLSpace.xs) {
            closeButton
            Button { picks = .source } label: {
                HStack(spacing: NLSpace.xs) {
                    NLText(title(pc, screen), .headline, isName: true).lineLimit(1)
                    NLIconView(.choose, .small)
                }
                .foregroundStyle(theme.colors.text)
                .frame(maxWidth: .infinity, minHeight: NLSpace.target)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(screen.isAway)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            .accessibilityHint(ScreenWords.choose)
            .accessibilityIdentifier("screen.source")
            menu(pc, screen)
        }
    }

    private func title(_ pc: PC, _ screen: PcScreenModel) -> String {
        switch screen.source {
        case let .window(_, title): title
        case .camera: ScreenWords.camera
        case .player: pc.name
        case .screen: screen.displays.count > 1 ? ScreenWords.screen(screen.number) : pc.name
        }
    }

    private var closeButton: some View {
        NLIconButton(.close, label: String(localized: "gamepad.close", defaultValue: "Close"), kind: .secondary) { dismiss() }
            .accessibilityIdentifier("screen.close")
    }

    // MARK: On its side

    @ViewBuilder
    private func sideways(_ pc: PC, _ screen: PcScreenModel, _ place: Place) -> some View {
        if isTyping, screen.source.takesInput {
            KeyBar(pc: pc, session: screen.takesInput ? session : nil) { isTyping = false }
                .padding(.horizontal, place.side)
                .frame(maxHeight: .infinity, alignment: .bottom)
                .padding(.bottom, 4)
        } else if hidesControls {
            Button { hidesControls = false } label: {
                Capsule().fill(.white.opacity(0.45)).frame(width: 36, height: 5)
                    .frame(width: 96, height: NLSpace.target)
                    .contentShape(.rect)
            }
            .accessibilityLabel(String(localized: "gamepad.show", defaultValue: "Show the controls"))
            .accessibilityIdentifier("screen.show_controls")
            .frame(maxWidth: .infinity)
        } else {
            let all = screen.source.takesInput ? shownButtons(screen) : []
            let half = (all.count + 1) / 2
            HStack(spacing: 0) {
                rail(place) {
                    closeButton
                    ForEach(all.prefix(half), id: \.self) { button($0, pc, screen) }
                }
                Spacer(minLength: 0)
                rail(place) {
                    menu(pc, screen)
                    NLIconButton(.conceal, label: String(localized: "gamepad.hide", defaultValue: "Hide the controls"), kind: .secondary) { hidesControls = true }
                        .accessibilityIdentifier("screen.hide_controls")
                    ForEach(all.dropFirst(half), id: \.self) { button($0, pc, screen) }
                }
            }
            .padding(.horizontal, place.side)
            .environment(\.nlSurface, .page)
        }
    }

    private func rail(_ place: Place, @ViewBuilder _ content: () -> some View) -> some View {
        ScrollView {
            VStack(spacing: NLSpace.xs, content: content).padding(.vertical, NLSpace.sm)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .frame(width: Place.rail)
    }

    // MARK: The picture

    private func glass(_ pc: PC, _ screen: PcScreenModel) -> some View {
        PictureGlass(
            video: screen.video, aspect: screen.aspect, mode: setup.mode == "pointer" ? .pointer : .touch, speed: speed,
            isLive: screen.takesInput, isShowing: screen.isShowing, isAnother: screen.size == nil,
            screens: (screen.source == .screen ? screen.displays.count : 0, screen.index), pointerColor: theme.colors.primary,
            send: { session?.send($0) }, goTo: { index in
                knowsSwipe = true
                if screen.displays.indices.contains(index) { screen.show(display: screen.displays[index].id) }
            }, link: link
        )
        .accessibilityElement()
        .accessibilityLabel(String(localized: "screen.of", defaultValue: "Screen of \(pc.name)"))
        .accessibilityAddTraits(.isImage)
        .accessibilityDirectTouch(screen.takesInput)
        .accessibilityIdentifier("screen.picture")
        // Words go the way of the language again, also over the PC's picture.
        .overlay { ScreenState(pc: pc, screen: screen) { picks = .source }.environment(\.layoutDirection, direction) }
        .overlay(alignment: .bottom) { hint(screen).environment(\.layoutDirection, direction) }
    }

    /// Said once each: what can't be seen.
    @ViewBuilder
    private func hint(_ screen: PcScreenModel) -> some View {
        let text: String? = if !screen.takesInput { nil } else if setup.mode == "pointer", !knowsPointer {
            String(localized: "screen.pointer_hint", defaultValue: "Drag to move the pointer, tap to click. Hold, then drag, to move things.")
        } else if screen.displays.count > 1, !knowsSwipe {
            String(localized: "screen.swipe_hint", defaultValue: "Swipe with three fingers to go to the next screen.")
        } else { nil }
        if let text {
            NLText(text, .footnote)
                .foregroundStyle(.white)
                .multilineTextAlignment(.center)
                // It lies over the picture, so it doesn't grow to cover it.
                .dynamicTypeSize(...DynamicTypeSize.xxLarge)
                .padding(.horizontal, NLSpace.sm)
                .padding(.vertical, NLSpace.xs)
                .background(.black.opacity(0.7), in: .rect(cornerRadius: 12))
                .padding(NLSpace.xs)
                .allowsHitTesting(false)
                .task(id: text) {
                    guard (try? await Task.sleep(for: .seconds(6))) != nil else { return }
                    if setup.mode == "pointer", !knowsPointer { knowsPointer = true } else { knowsSwipe = true }
                }
        }
    }

    // MARK: Buttons

    private func shownButtons(_ screen: PcScreenModel) -> [ScreenButton] {
        let tiles = model.pc(request.pc)?.deck?.pages.flatMap(\.tiles) ?? []
        return setup.buttons.filter { button in
            switch button {
            // With touch the finger is the left button.
            case .leftClick: setup.mode == "pointer"
            case let .deck(id): tiles.contains { $0.id == id }
            default: true
            }
        }
    }

    private func buttons(_ pc: PC, _ screen: PcScreenModel) -> some View {
        ForEach(shownButtons(screen), id: \.self) { button($0, pc, screen) }
    }

    private func button(_ button: ScreenButton, _ pc: PC, _ screen: PcScreenModel) -> some View {
        let tile = pc.deck?.pages.flatMap(\.tiles).first { button == .deck($0.id) }
        let isPointer = setup.mode == "pointer"
        let label = switch button {
        case .mode: isPointer
            ? String(localized: "screen.mode_pointer", defaultValue: "A finger moves the pointer. Change to touch")
            : String(localized: "screen.mode_touch", defaultValue: "A finger touches the PC. Change to the pointer")
        default: tile?.shownLabel ?? button.title
        }
        let icon = button == .mode ? (isPointer ? NLIcon.pointer : .touch) : tile?.shownIcon(pc.deckState) ?? button.icon
        return NLIconButton(icon, label: label, kind: tile?.isOn(pc.deckState) == true ? .primary : .secondary, isLoading: tile.map { deck.pressing.contains($0.id) } ?? false) {
            press(button, tile)
        }
        .disabled(!screen.takesInput && button != .mode)
        .accessibilityIdentifier("screen.button.\(button.name)")
    }

    private func press(_ button: ScreenButton, _ tile: DeckTile?) {
        if let input = button.input { session?.send(input) }
        switch button {
        case .mode: setup.mode = setup.mode == "pointer" ? "touch" : "pointer"
        case .leftClick: link.click(.left)
        case .rightClick: link.click(.right)
        case .keyboard: isTyping = true
        case .deck:
            guard let tile else { return }
            if tile.power != nil { asking = tile } else { press(tile) }
        default: break
        }
    }

    private func press(_ tile: DeckTile) {
        let (model, id) = (model, request.pc)
        Task {
            await deck.press(tile) { tile in
                try await model.attempt { try await $0.deckPress(id: id, tile: tile) }
            } access: {
                do {
                    try await model.attempt { try await $0.remoteCheck(id: id) }
                    return .allowed
                } catch {
                    return RemoteAccess(error)
                }
            }
            if deck.failed.contains(tile.id) || (deck.commandsAreOff && tile.runsCommands), let pc = model.pc(id) {
                message = NLMessage(
                    deck.commandsAreOff
                        ? String(localized: "deck.commands_off", defaultValue: "Turn on commands for this iPhone on \(pc.name).")
                        : String(localized: "screen.tile_failed", defaultValue: "\(pc.name) couldn't do that."),
                    isError: true
                )
            }
        }
    }

    private func menu(_ pc: PC, _ screen: PcScreenModel) -> some View {
        Menu {
            Button(ScreenWords.choose, systemImage: NLIcon.pcScreen.systemName) { picks = .source }.disabled(screen.isAway)
            Button(ScreenWords.quality, systemImage: NLIcon.tune.systemName) { picks = .quality }
            if sendsSound, screen.source == .screen {
                Toggle(isOn: Binding(get: { screen.hasSound }, set: { isOn in
                    wantsSound = isOn
                    screen.setSound(isOn)
                    if !isOn { sound.stop() }
                })) { Label(String(localized: "screen.sound", defaultValue: "Sound on this iPhone"), systemImage: NLIcon.volume.systemName) }
            }
            Button(String(localized: "screen.turn", defaultValue: "Turn the picture"), systemImage: NLIcon.turn.systemName) { ScreenTurning.turn(sideways: !isSideways) }
            if screen.source.takesInput {
                Button(String(localized: "screen.buttons", defaultValue: "Choose the buttons"), systemImage: NLIcon.edit.systemName) { picks = .buttons }
            }
        } label: {
            NLIconView(.more)
                .foregroundStyle(theme.ink(.page).onTile)
                .frame(width: NLSpace.target, height: NLSpace.target)
                .background(theme.ink(.page).tile, in: .rect(cornerRadius: min(theme.shape.button, 22)))
        }
        .accessibilityLabel(String(localized: "history.more", defaultValue: "More"))
        .accessibilityIdentifier("screen.menu")
    }

    @ViewBuilder
    private func sheet(_ pick: Pick) -> some View {
        if let pc = model.pc(request.pc), let screen {
            switch pick {
            case .source: ScreenSourceSheet(pc: pc, screen: screen)
            case .quality:
                ScreenQualitySheet(quality: screen.quality) { next in
                    (sharpness, smoothness) = (next.height, next.rate)
                    screen.set(next)
                }
            case .buttons: ScreenButtonsSheet(pc: pc, setup: $setup)
            }
        }
    }
}

/// Typing with the iPhone on its side: a field over the keyboard, and the keys it lacks.
private struct KeyBar: View {
    let pc: PC
    let session: RemoteSession?
    let close: () -> Void

    @Environment(\.nlTheme) private var theme
    @State private var isTyping = true
    @State private var modifiers: [KeyModifier] = []

    var body: some View {
        HStack(spacing: NLSpace.xs) {
            TypingField(
                isTyping: $isTyping, modifiers: $modifiers, lost: session?.typingLost ?? 0,
                label: String(localized: "remote.type_on", defaultValue: "Type on \(pc.name)"),
                font: .preferredFont(forTextStyle: .body), textColor: theme.colors.text, send: { session?.send($0) }
            )
            .frame(maxHeight: 44)
            .background(theme.colors.card, in: .rect(cornerRadius: theme.shape.tile))
            ForEach([RemoteKey.escape, .tab]) { key in
                KeyCap(title: key.title) { session?.send(.key(key.id, [])) }.accessibilityLabel(key.spoken)
            }
            NLIconButton(.hideKeyboard, label: String(localized: "remote.close_keyboard", defaultValue: "Close the keyboard"), kind: .secondary, action: close)
        }
        .onChange(of: isTyping) { if !isTyping { close() } }
    }
}

/// What's over the picture while there's none, or while the PC can't be used.
private struct ScreenState: View {
    let pc: PC
    let screen: PcScreenModel
    let choose: () -> Void

    @Environment(AppModel.self) private var model

    var body: some View {
        if !pc.isConnected {
            card { PCOfflineNotice(pc: pc) }
        } else if let trouble = screen.trouble {
            switch trouble {
            case .notAllowed:
                notice(
                    String(localized: "remote.denied_title", defaultValue: "Allow this iPhone on \(pc.name)"),
                    String(localized: "screen.not_allowed", defaultValue: "It's asking now. Its screen shows here as soon as you allow it.")
                ).accessibilityIdentifier("screen.not_allowed")
            case .declined:
                notice(String(localized: "problem.declined", defaultValue: "It was declined on \(pc.name)."), nil, Self.again, { screen.tryAgain() })
                    .accessibilityIdentifier("screen.declined")
            case .failed where screen.source != .screen:
                notice(String(localized: "screen.gone", defaultValue: "This can't be shown any more."), nil, ScreenWords.choose, choose)
                    .accessibilityIdentifier("screen.gone")
            case .failed:
                notice(
                    String(localized: "screen.failed", defaultValue: "\(pc.name) can't share its screen now."),
                    String(localized: "screen.failed_how", defaultValue: "Unlock it, and look there whether it asks for something."), Self.again, { screen.tryAgain() }
                ).accessibilityIdentifier("screen.failed")
            case .ended:
                notice(String(localized: "screen.ended", defaultValue: "\(pc.name) stopped sharing its screen."), nil, Self.again, { screen.tryAgain() })
                    .accessibilityIdentifier("screen.ended")
            case .tooOld:
                notice(String(localized: "screen.too_old", defaultValue: "Update NectarLink on \(pc.name) to see this here."), nil, ScreenWords.choose, choose)
                    .accessibilityIdentifier("screen.too_old")
            case .away:
                notice(String(localized: "screen.away", defaultValue: "PC screen works only while your iPhone is on the same network as \(pc.name)."))
                    .accessibilityIdentifier("screen.away")
            }
        } else if let isLocked = screen.coveredByLock {
            notice(
                isLocked
                    ? String(localized: "screen.locked", defaultValue: "The PC is locked. Unlock it there, then go on here.")
                    : String(localized: "screen.asks", defaultValue: "Windows asks something on the PC. Answer it there, then go on here.")
            ).accessibilityIdentifier("screen.covered")
        } else if !screen.isShowing {
            VStack(spacing: NLSpace.sm) {
                NLSpinner()
                NLText(String(localized: "screen.waiting", defaultValue: "Waiting for the picture of \(pc.name)."), .callout)
            }
            .foregroundStyle(.white)
            .multilineTextAlignment(.center)
            .padding(NLSpace.md)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("screen.waiting")
            .allowsHitTesting(false)
        }
    }

    private static var again: String { String(localized: "pc.try_again", defaultValue: "Try again") }

    private func notice(_ title: String, _ text: String? = nil, _ button: String? = nil, _ action: @escaping () -> Void = {}) -> some View {
        card {
            NLCard {
                NLText(title, .headline)
                if let text { NLText(text, .callout) }
                if let button { NLButton(button, size: .compact, action: action) }
            }
        }
        .accessibilityElement(children: .contain)
    }

    private func card(@ViewBuilder _ content: () -> some View) -> some View {
        ViewThatFits(in: .vertical) {
            content()
            ScrollView { content() }
        }
        .frame(maxWidth: 380)
        .padding(NLSpace.xs)
    }
}
