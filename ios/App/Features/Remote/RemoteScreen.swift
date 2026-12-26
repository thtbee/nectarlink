// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// The iPhone as the PC's touchpad, keyboard and slide remote.
struct RemoteScreen: View {
    enum Mode: String, CaseIterable {
        case touchpad, air, keyboard, slides

        var title: String {
            switch self {
            case .touchpad: String(localized: "remote.touchpad", defaultValue: "Touchpad")
            case .air: String(localized: "remote.air", defaultValue: "Air mouse")
            case .keyboard: String(localized: "remote.keyboard", defaultValue: "Keyboard")
            case .slides: String(localized: "remote.slides", defaultValue: "Slides")
            }
        }
    }

    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.scenePhase) private var phase
    @AppStorage("remote.mode") private var mode = Mode.touchpad
    @State private var session: RemoteSession?
    @State private var timer = SlideTimer()
    @State private var dictation = Dictation()
    @State private var showsGamepad = false

    var body: some View {
        Group {
            if let pc = model.pc {
                content(pc)
            } else {
                ScrollView { NoPCYet(String(localized: "remote.no_pc", defaultValue: "Pair your PC to control it from here."), icon: .remote) }
            }
        }
        .nlPage()
        .nlTitle(String(localized: "remote.title", defaultValue: "Remote"))
        .toolbar {
            PCSwitchItem()
            ToolbarItem(placement: .topBarTrailing) {
                if let pc = model.pc, pc.showsItsScreen {
                    Button(ScreenWords.title, systemImage: NLIcon.pcScreen.systemName) { router.viewer = ScreenRequest(pc: pc.id) }
                        .disabled(!pc.isConnected)
                        .accessibilityIdentifier("remote.screen")
                }
            }
            ToolbarItem(placement: .topBarTrailing) {
                if let pc = model.pc, pc.canUse("input.gamepad") {
                    Button(String(localized: "gamepad.title", defaultValue: "Gamepad"), systemImage: NLIcon.gamepad.systemName) { showsGamepad = true }
                        .disabled(!pc.isConnected)
                        .accessibilityIdentifier("remote.gamepad")
                }
            }
        }
        .environment(\.dictation, dictation)
        .onDisappear { dictation.stop() }
        .onChange(of: phase) { if phase == .background { dictation.stop() } }
        .fullScreenCover(isPresented: $showsGamepad) {
            if let pc = model.pc { GamepadScreen(pcID: pc.id) }
        }
    }

    private func content(_ pc: PC) -> some View {
        VStack(spacing: NLSpace.sm) {
            Picker(String(localized: "remote.mode", defaultValue: "What to use"), selection: $mode) {
                ForEach(Mode.allCases, id: \.self) { Text(verbatim: $0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("remote.mode")
            controls(pc)
        }
        .padding(.horizontal, NLSpace.page)
        .padding(.top, NLSpace.xs)
        .padding(.bottom, NLSpace.sm)
        .task(id: SessionKey(pc: pc.id, isConnected: pc.isConnected, core: model.node.map(ObjectIdentifier.init))) {
            await open(pc)
        }
    }

    @ViewBuilder
    private func controls(_ pc: PC) -> some View {
        let access = pc.isConnected ? session?.access ?? .checking : .offline
        switch access {
        case .denied:
            blocked(
                String(localized: "remote.denied_title", defaultValue: "Allow this iPhone on \(pc.name)"),
                String(localized: "remote.denied", defaultValue: "It's asking now. You can also allow it there in NectarLink's Settings, under Control."),
                icon: .locked
            )
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("remote.denied")
        case .unsupported:
            blocked(
                String(localized: "remote.unsupported_title", defaultValue: "NectarLink on \(pc.name) is too old"),
                String(localized: "remote.unsupported", defaultValue: "Update it there to control this PC from your iPhone."),
                icon: .retry
            )
        case .offline:
            VStack(spacing: NLSpace.sm) {
                PCOfflineNotice(pc: pc)
                page(pc, session: nil).disabled(true)
            }
        case .checking, .allowed:
            page(pc, session: session)
        }
    }

    @ViewBuilder
    private func page(_ pc: PC, session: RemoteSession?) -> some View {
        switch mode {
        case .touchpad: TouchpadPage(pc: pc, session: session)
        case .air: AirMousePage(pc: pc, session: session)
        case .keyboard: KeyboardPage(pc: pc, session: session) { mode = .touchpad }
        case .slides: SlidesPage(pc: pc, session: session, timer: $timer)
        }
    }

    /// In place of the controls while the PC takes none: they'd look ready and do nothing.
    private func blocked(_ title: String, _ message: String, icon: NLIcon) -> some View {
        ScrollView { NLEmpty(title, message: message, icon: icon) }
            .scrollBounceBehavior(.basedOnSize)
    }

    private struct SessionKey: Hashable {
        var pc: String
        var isConnected: Bool
        var core: ObjectIdentifier?
    }

    /// Runs while this PC is on screen, and again when it connects or the core was restarted.
    private func open(_ pc: PC) async {
        guard pc.isConnected, let node = model.node else {
            session = nil
            return
        }
        let session = RemoteSession(pcID: pc.id, node: node)
        self.session = session
        await session.watchAccess()
    }
}

/// The pad with its scroll strip, the same under Touchpad and over the keyboard.
struct Pad: View {
    let pc: PC
    let session: RemoteSession?
    var showsHint = true

    @AppStorage(RemoteSettings.speedKey) private var speed = RemoteSettings.speedDefault
    @Environment(\.nlTheme) private var theme
    @Environment(\.isEnabled) private var isEnabled
    @State private var isDragging = false

    var body: some View {
        HStack(spacing: NLSpace.xs) {
            pad
            ScrollStripView { notches in session?.send(.scroll(dx: 0, dy: notches)) }
                .frame(width: 36)
        }
        // A mouse has its wheel and buttons on the same side in every language.
        .environment(\.layoutDirection, .leftToRight)
        .defersSystemGestures(on: .all)
    }

    private var pad: some View {
        let ink = theme.ink(.card)
        let shape = RoundedRectangle(cornerRadius: theme.shape.card, style: .continuous)
        return TouchpadSurface(
            sensitivity: speed,
            gestures: pc.offers("input.gestures"),
            markColor: theme.colors.primary,
            send: { session?.send($0) },
            onDragging: { isDragging = $0 }
        )
        .background { if isEnabled { shape.fill(theme.colors.card) } }
        .overlay(alignment: .topTrailing) {
            if pc.canUse("input.magnifier"), isEnabled { Magnifier(session: session).padding(NLSpace.xs) }
        }
        .overlay(alignment: .bottom) {
            if showsHint, isEnabled {
                NLText(String(localized: "remote.pad_hint", defaultValue: "Drag to move, tap to click. Two fingers scroll or right-click. Tap, then hold and drag to move things."), .footnote)
                    .foregroundStyle(ink.secondary)
                    .multilineTextAlignment(.center)
                    .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                    .padding(NLSpace.md)
                    .allowsHitTesting(false)
            }
        }
        .overlay {
            shape.strokeBorder(isDragging ? theme.colors.primary : isEnabled ? ink.outline : ink.line, lineWidth: isDragging ? 2 : 1)
                .allowsHitTesting(false)
        }
        .clipShape(shape)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(RemoteScreen.Mode.touchpad.title)
        .accessibilityIdentifier("remote.pad")
        .accessibilityDirectTouch(isEnabled)
    }
}

/// A scroll wheel to drag, beside the pad.
struct ScrollStripView: View {
    let scroll: (Double) -> Void

    @Environment(\.nlTheme) private var theme
    @Environment(\.isEnabled) private var isEnabled
    @State private var strip = ScrollStrip()
    @State private var last: Double?
    @State private var offset = 0.0

    var body: some View {
        let ink = theme.ink(.card)
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        GeometryReader { space in
            let travel = max(0, (space.size.height - 48) / 2)
            ZStack {
                if isEnabled { shape.fill(theme.colors.card) }
                shape.strokeBorder(!isEnabled ? ink.line : last == nil ? ink.outline : theme.colors.primary, lineWidth: last == nil ? 1 : 2)
                Capsule().fill(ink.line).frame(width: 2).padding(.vertical, NLSpace.sm)
                Capsule()
                    .fill(!isEnabled ? ink.line : last == nil ? ink.outline : theme.colors.primary)
                    .frame(width: 12, height: 24)
                    .offset(y: min(max(offset, -travel), travel))
            }
        }
        .contentShape(.rect)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { drag in
                    let step = drag.location.y - (last ?? drag.startLocation.y)
                    last = drag.location.y
                    offset = drag.translation.height
                    if let notches = strip.drag(points: step) { scroll(notches) }
                }
                .onEnded { _ in
                    last = nil
                    offset = 0
                    strip = ScrollStrip()
                }
        )
        .nlAnimation(.snappy, value: last == nil)
        .accessibilityElement()
        .accessibilityLabel(String(localized: "remote.scroll_strip", defaultValue: "Scroll wheel"))
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: scroll(-1)
            case .decrement: scroll(1)
            @unknown default: break
            }
        }
    }
}

/// The settings of Remote that live on this iPhone.
enum RemoteSettings {
    static let speedKey = "remote.speed"
    static let speedDefault = 1.0
    static let speedRange = 0.5...2.5
}
