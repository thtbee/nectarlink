// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

/// An iPhone on a stand as a desk or bedside clock. At rest it shows the time, the date, the to-do
/// list, the battery and what the PC plays, with nothing to press. A tap brings the controls, and
/// they go six seconds after the last touch.
struct DeskScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @State private var store = DeskTaskStore.shared
    @State private var style = DeskStyle.load()
    @State private var night = DeskNight()
    @State private var isAwake = false
    @State private var touched = Date.now
    @State private var opened: Opened?
    @State private var place: Place?
    @State private var light = DeskLight()
    @State private var battery = DeskBattery()
    /// What the reminder and the controls take of the screen: the clock keeps clear of both.
    @State private var reminderHeight = 0.0
    @State private var trayHeight = 0.0

    private enum Opened: Identifiable {
        case tasks, style, outputs
        var id: Self { self }
    }

    private enum Place: Identifiable {
        case remote, deck
        var id: Self { self }
    }

    private static let controlsStay = Stays.seconds(6)

    var body: some View {
        TimelineView(.everyMinute) { context in
            let now = context.date
            GeometryReader { space in
                let due = store.due(at: now)
                let top = due == nil ? 0 : reminderHeight, bottom = isAwake ? trayHeight : 0
                ZStack(alignment: .bottom) {
                    background.ignoresSafeArea()
                    DeskFace(
                        style: style, tasks: visibleTasks(at: now), isNight: night.isNight, isSideways: height == .compact,
                        room: CGSize(width: space.size.width, height: max(space.size.height - top - bottom, 0)), now: now,
                        pc: model.pc, battery: battery, isAwake: isAwake
                    ) { store.toggle($0) }
                        .offset(reduceMotion ? .zero : DeskDrift.offset(minute: Int(now.timeIntervalSince1970 / 60)))
                        .animation(reduceMotion ? nil : .easeInOut(duration: 1.6), value: now)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .padding(.top, top)
                        .padding(.bottom, bottom)
                    if let due {
                        DeskReminder(task: due, now: now, isNight: night.isNight) { store.answer(due.id) } snooze: { store.snooze(due.id) } done: { store.toggle(due.id) }
                            .padding(NLSpace.md)
                            .onGeometryChange(for: Double.self) { $0.size.height } action: { reminderHeight = $0 }
                            .frame(maxHeight: .infinity, alignment: .top)
                            .transition(.opacity)
                    }
                    if isAwake {
                        DeskTray(
                            pc: model.pc, isNight: night.isNight, isSideways: height == .compact, showsMedia: style.showsMedia,
                            toggleNight: { night.toggle() }, openTasks: { opened = .tasks }, openStyle: { opened = .style }, openOutputs: { opened = .outputs }, openRemote: { place = .remote },
                            openDeck: { place = .deck }, leave: { dismiss() }
                        )
                        .padding(.horizontal, NLSpace.sm)
                        .padding(.bottom, NLSpace.xs)
                        .onGeometryChange(for: Double.self) { $0.size.height } action: { trayHeight = $0 }
                        .simultaneousGesture(DragGesture(minimumDistance: 0).onChanged { _ in touched = .now })
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                    }
                }
            }
            .onChange(of: now, initial: true) { tick(now) }
        }
        .contentShape(.rect)
        .onTapGesture { wake(!isAwake) }
        .nlAnimation(.standard, value: isAwake)
        .animation(.easeInOut(duration: reduceMotion ? 0.1 : 1.4), value: night.isNight)
        .accessibilityAction(.escape) { dismiss() }
        .deskTheme(theme)
        .statusBarHidden()
        .persistentSystemOverlays(.hidden)
        .turnsWithPhone()
        .keepsScreenOn(true)
        .sheet(item: $opened) { opened in
            Group {
                switch opened {
                case .tasks: DeskTasksSheet(store: store)
                case .style: DeskStyleSheet(style: $style) { self.opened = .tasks }
                case .outputs: if let pc = model.pc { PcOutputsSheet(pcID: pc.id) }
                }
            }
            .deskSheet(theme)
        }
        .fullScreenCover(item: $place) { place in
            if let pc = model.pc { DeskPlace(pc: pc, isDeck: place == .deck) }
        }
        .onChange(of: style) {
            style.save()
            tick(.now)
        }
        .onChange(of: [night.isNight, isAwake, opened != nil, place != nil], initial: true) { dim() }
        .onChange(of: phase) { phase == .active ? dim() : light.restore() }
        .onDisappear { light.restore() }
        .task(id: Rest(isAwake: isAwake, touched: touched, isOpen: opened != nil || place != nil)) { await rest() }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("desk")
    }

    /// Always dark, whichever the app is: it stands by a bed.
    private var theme: NLTheme { NLTheme(look: model.appearance.look, dark: true, seed: model.appearance.seed) }

    private struct Rest: Hashable {
        var isAwake: Bool
        var touched: Date
        var isOpen: Bool
    }

    private func wake(_ awake: Bool) {
        touched = .now
        isAwake = awake
    }

    /// The controls go by themselves, but never under VoiceOver.
    private func rest() async {
        guard isAwake, opened == nil, place == nil, !voiceOver else { return }
        guard (try? await Task.sleep(for: .seconds(Self.controlsStay))) != nil else { return }
        isAwake = false
    }

    private func tick(_ now: Date) {
        night.clock(says: style.isNight(minute: DeskStyle.minute(of: now)))
        if style.clearsTasksDaily { store.clearDaily(at: now) }
    }

    private func dim() {
        guard night.isNight else { return light.restore() }
        light.dim(to: isAwake || opened != nil || place != nil ? DeskNight.brightnessAwake : DeskNight.brightness)
    }

    private func visibleTasks(at now: Date) -> [DeskTask] {
        guard style.showsTasks, !(night.isNight && style.hidesTasksAtNight) else { return [] }
        return DeskTasks.ordered(store.tasks)
    }

    @ViewBuilder private var background: some View {
        switch style.background {
        case .black: Color.black
        case .graphite: Color(white: 0.052)
        case .accent:
            Color.black.overlay { LinearGradient(colors: [theme.colors.primary.opacity(0.16), theme.colors.primary.opacity(0.03)], startPoint: .top, endPoint: .bottom) }
        }
    }
}

extension View {
    /// Dark for this view alone: `nlTheme` would turn the whole window.
    func deskTheme(_ theme: NLTheme) -> some View {
        environment(\.nlTheme, theme).environment(\.nlSurface, .page).environment(\.colorScheme, .dark).tint(theme.colors.primary)
    }
}

extension View {
    /// A sheet over the clock, dark with its bars and its keyboard.
    func deskSheet(_ theme: NLTheme) -> some View {
        deskTheme(theme).presentationBackground(theme.colors.page).preferredColorScheme(.dark)
    }
}

/// The screen as dim as iOS lets an app make it, and as bright as it was once that's over.
@MainActor
final class DeskLight {
    private var before: CGFloat?

    private var screen: UIScreen? {
        UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.screen }.first
    }

    func dim(to brightness: Double) {
        guard let screen else { return }
        if before == nil { before = screen.brightness }
        screen.brightness = min(brightness, before ?? 1)
    }

    func restore() {
        guard let before, let screen else { return }
        screen.brightness = before
        self.before = nil
    }
}

/// This iPhone's own charge.
@MainActor
@Observable
final class DeskBattery {
    private(set) var level: Int?
    private(set) var isCharging = false

    init() { read() }

    func read() {
        let device = UIDevice.current
        #if DEBUG
        if ScreenStates.isActive {
            (level, isCharging) = (76, true)
            return
        }
        #endif
        device.isBatteryMonitoringEnabled = true
        level = device.batteryLevel < 0 ? nil : Int((device.batteryLevel * 100).rounded())
        isCharging = device.batteryState == .charging || device.batteryState == .full
    }
}

/// Deck or Remote over the clock, with a way back to it.
private struct DeskPlace: View {
    let pc: PC
    let isDeck: Bool
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if isDeck { DeckScreen(pcID: pc.id) } else { RemoteScreen() }
            }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button(String(localized: "desk.back", defaultValue: "Back to the clock"), systemImage: NLIcon.waiting.systemName) { dismiss() }
                        .accessibilityIdentifier("desk.back")
                }
            }
        }
    }
}

// MARK: - At rest

/// The time and what stands with it.
private struct DeskFace: View {
    let style: DeskStyle
    let tasks: [DeskTask]
    let isNight: Bool
    let isSideways: Bool
    let room: CGSize
    let now: Date
    let pc: PC?
    let battery: DeskBattery
    let isAwake: Bool
    let toggle: (UUID) -> Void

    @Environment(\.nlTheme) private var theme

    var body: some View {
        let hasCompany = !tasks.isEmpty && !isAwake
        Group {
            if isSideways {
                HStack(spacing: NLSpace.lg) {
                    VStack(spacing: NLSpace.sm) { clock(hasCompany) }.frame(maxWidth: .infinity)
                    if hasCompany { DeskTaskLines(tasks: tasks, now: now, isNight: isNight, most: 4, toggle: toggle).frame(width: room.width * 0.38) }
                }
                .padding(.horizontal, DeskDrift.width)
            } else {
                VStack(spacing: NLSpace.lg) {
                    VStack(spacing: NLSpace.sm) { clock(hasCompany) }
                    if hasCompany { DeskTaskLines(tasks: tasks, now: now, isNight: isNight, most: 5, toggle: toggle).padding(.horizontal, NLSpace.lg) }
                }
            }
        }
        .foregroundStyle(ink)
    }

    private var ink: Color { isNight ? theme.colors.text.opacity(0.45) : theme.colors.text }

    @ViewBuilder
    private func clock(_ hasCompany: Bool) -> some View {
        let parts = DeskTime(now, style: style)
        let size = DeskClockSize.points(
            in: room, face: shownFace, extra: (parts.half == nil ? 0 : 1) + (style.showsSeconds ? 1 : 0), isStacked: style.isStacked, isSideways: isSideways,
            hasCompany: hasCompany
        )
        Group {
            if style.isStacked, !isSideways {
                VStack(spacing: -size * 0.18) {
                    Text(verbatim: parts.hour)
                    Text(verbatim: parts.minute)
                    small(parts, size)
                }
            } else {
                HStack(alignment: .firstTextBaseline, spacing: size * 0.06) {
                    Text(verbatim: "\(parts.hour):\(parts.minute)")
                    small(parts, size)
                }
            }
        }
        .font(font(size))
        .lineLimit(1)
        .minimumScaleFactor(0.5)
        // A clock is read from left to right everywhere.
        .environment(\.layoutDirection, .leftToRight)
        .accessibilityElement()
        .accessibilityLabel(Text(now, style: .time))
        .accessibilityIdentifier("desk.time")
        // On its side there's only room for the time over the controls.
        if style.showsDate, !(isAwake && isSideways) {
            NLText(now.formatted(.dateTime.weekday(.wide).day().month(.wide)), .title).foregroundStyle(ink.opacity(0.85))
        }
        if !(isAwake && isSideways) { line }
    }

    /// Seconds and AM or PM, small beside the time.
    @ViewBuilder
    private func small(_ parts: DeskTime, _ size: Double) -> some View {
        if style.showsSeconds || parts.half != nil {
            HStack(alignment: .firstTextBaseline, spacing: size * 0.05) {
                if style.showsSeconds {
                    TimelineView(.periodic(from: .now, by: 1)) { context in
                        Text(verbatim: String(format: "%02d", Calendar.current.component(.second, from: context.date))).monospacedDigit()
                    }
                }
                if let half = parts.half { Text(verbatim: half) }
            }
            .font(font(size * 0.3))
            .opacity(0.75)
        }
    }

    private var shownFace: DeskStyle.Face { style.face == .theme ? (theme.look == .graphite ? .serif : .sans) : style.face }

    private func font(_ size: Double) -> Font {
        switch shownFace {
        case .theme, .sans: .system(size: size, weight: .semibold, design: .rounded).monospacedDigit()
        case .serif: .system(size: size, weight: .regular, design: .serif).monospacedDigit()
        case .mono: .system(size: size, weight: .medium, design: .monospaced)
        }
    }

    /// One quiet line: what plays, the iPhone's charge, the PC's.
    @ViewBuilder private var line: some View {
        VStack(spacing: NLSpace.xs) {
            if style.showsMedia, let pc, pc.isConnected, let player = pc.players.first(where: \.playing) {
                HStack(spacing: NLSpace.xs) {
                    NLIconView(.music, .small)
                    NLText([player.title ?? player.app, player.artist].compactMap { $0?.isEmpty == false ? $0 : nil }.joined(separator: " · "), .callout, isName: true)
                        .lineLimit(1)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("desk.playing")
            }
            if style.showsBattery {
                HStack(spacing: NLSpace.md) {
                    if let level = battery.level { charge(.phone, level, battery.isCharging, String(localized: "desk.this_iphone", defaultValue: "This iPhone")) }
                    if let pc, pc.isConnected, let theirs = pc.battery { charge(pc.kind == .laptop ? .laptop : .pc, Int(theirs.level), theirs.charging, pc.name) }
                }
                .onChange(of: now) { battery.read() }
            }
        }
        .foregroundStyle(ink.opacity(0.75))
        .padding(.top, NLSpace.xs)
    }

    private func charge(_ icon: NLIcon, _ level: Int, _ isCharging: Bool, _ name: String) -> some View {
        HStack(spacing: NLSpace.xxs) {
            NLIconView(icon, .small)
            NLText((Double(level) / 100).formatted(.percent.precision(.fractionLength(0))), .callout)
            if isCharging { NLIconView(.charging, .small) }
        }
        .accessibilityElement()
        .accessibilityLabel(name)
        .accessibilityValue((Double(level) / 100).formatted(.percent.precision(.fractionLength(0))))
    }
}

/// The time in its parts, by the iPhone's own 12 or 24 hours.
struct DeskTime: Equatable {
    let hour: String
    let minute: String
    /// AM or PM, where the iPhone uses them.
    let half: String?

    init(_ date: Date, style: DeskStyle = DeskStyle(), locale: Locale = .current, calendar: Calendar = .current) {
        let parts = calendar.dateComponents([.hour, .minute], from: date)
        let hours = parts.hour ?? 0
        let isTwelve = locale.hourCycle == .oneToTwelve || locale.hourCycle == .zeroToEleven
        hour = isTwelve ? String(hours % 12 == 0 && locale.hourCycle == .oneToTwelve ? 12 : hours % 12) : String(format: "%02d", hours)
        minute = String(format: "%02d", parts.minute ?? 0)
        half = isTwelve ? (hours < 12 ? calendar.amSymbol : calendar.pmSymbol) : nil
    }
}

/// The list beside the time: a tap ticks one.
private struct DeskTaskLines: View {
    let tasks: [DeskTask]
    let now: Date
    let isNight: Bool
    let most: Int
    let toggle: (UUID) -> Void
    @Environment(\.nlTheme) private var theme

    var body: some View {
        let open = tasks.count { !$0.isDone }
        // The last row makes way for the line that says how many there are.
        let rows = tasks.count > most && open > most ? most - 1 : min(tasks.count, most)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(tasks.prefix(rows)) { task in
                Button { toggle(task.id) } label: {
                    HStack(spacing: NLSpace.sm) {
                        DeskTick(isDone: task.isDone)
                        NLText(task.text, .body, isName: true).strikethrough(task.isDone).opacity(task.isDone ? 0.5 : 1).lineLimit(1)
                        Spacer(minLength: NLSpace.xs)
                        DeskDue(task: task, now: now)
                    }
                    .frame(minHeight: NLSpace.target)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                // A sleepy hand ticks nothing. Not `disabled`, which would dim it once more.
                .allowsHitTesting(!isNight)
                .accessibilityAddTraits(task.isDone ? .isSelected : [])
            }
            if open > rows {
                NLText(String(localized: "desk.more", defaultValue: "\(open - rows) more"), .callout).opacity(0.7).frame(minHeight: 32)
            }
        }
        .opacity(isNight ? 0.85 : 1)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("desk.tasks")
    }
}

struct DeskTick: View {
    let isDone: Bool
    @Environment(\.nlTheme) private var theme

    var body: some View {
        ZStack {
            Circle().strokeBorder(theme.colors.textSecondary.opacity(isDone ? 0 : 1), lineWidth: 1.5)
            if isDone {
                Circle().fill(theme.colors.primary)
                NLIcon.check.image.font(.caption2.weight(.bold)).foregroundStyle(theme.colors.onPrimary)
            }
        }
        .frame(width: 22, height: 22)
        .accessibilityHidden(true)
    }
}

/// A task's time: quiet, then in the look's color within the hour, then a bell once it passed.
struct DeskDue: View {
    let task: DeskTask
    let now: Date
    @Environment(\.nlTheme) private var theme

    var body: some View {
        if let due = task.shownTime() {
            let tone = DeskTasks.tone(due, at: now)
            HStack(spacing: NLSpace.xxs) {
                if tone == .overdue { NLIconView(.notifications, .small) } else if tone == .soon { NLIconView(.waiting, .small) }
                NLText(DeskTasks.text(due, at: now), .callout).monospacedDigit()
            }
            .foregroundStyle(tone == .later ? theme.colors.textSecondary : tone == .soon ? theme.colors.primary : theme.ink(.page).warning)
            .accessibilityElement()
            .accessibilityLabel(
                tone == .overdue
                    ? String(localized: "desk.was_due", defaultValue: "Was due \(DeskTasks.text(due, at: now))")
                    : String(localized: "desk.is_due", defaultValue: "Due \(DeskTasks.text(due, at: now))")
            )
        }
    }
}

/// A reminder on the clock: a tap puts it away and keeps the task.
private struct DeskReminder: View {
    let task: DeskTask
    let now: Date
    let isNight: Bool
    let away: () -> Void
    let snooze: () -> Void
    let done: () -> Void

    var body: some View {
        NLCard(.hero) {
            HStack(alignment: .top, spacing: NLSpace.sm) {
                VStack(alignment: .leading, spacing: NLSpace.xxs) {
                    NLText(task.text, .headline, isName: true).lineLimit(3)
                    if let due = task.shownTime() { NLText(DeskTasks.text(due, at: now), .callout) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                NLIconButton(.close, label: String(localized: "desk.away", defaultValue: "Put it away"), action: away)
                    .accessibilityIdentifier("desk.reminder.away")
            }
            NLWrap {
                // At night there's no Done, so a sleepy hand can't tick it.
                if !isNight { NLButton(String(localized: "desk.done", defaultValue: "Done"), size: .compact, action: done).accessibilityIdentifier("desk.reminder.done") }
                NLButton(String(localized: "desk.snooze", defaultValue: "In 10 minutes"), kind: .secondary, size: .compact, action: snooze)
                    .accessibilityIdentifier("desk.reminder.snooze")
            }
        }
        .frame(maxWidth: 420)
        .opacity(isNight ? 0.7 : 1)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("desk.reminder")
    }
}

// MARK: - The controls

private struct DeskTray: View {
    let pc: PC?
    let isNight: Bool
    let isSideways: Bool
    let showsMedia: Bool
    let toggleNight: () -> Void
    let openTasks: () -> Void
    let openStyle: () -> Void
    let openOutputs: () -> Void
    let openRemote: () -> Void
    let openDeck: () -> Void
    let leave: () -> Void

    @Environment(AppModel.self) private var model
    @State private var isWaking = false

    var body: some View {
        Group {
            if isSideways {
                HStack(alignment: .bottom, spacing: NLSpace.sm) {
                    if hasPlayer { player.frame(maxWidth: .infinity) }
                    actions.frame(maxWidth: hasPlayer ? .infinity : 520)
                }
            } else {
                VStack(spacing: NLSpace.sm) {
                    if hasPlayer { player }
                    actions
                }
            }
        }
        .environment(\.nlSurface, .page)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("desk.tray")
    }

    private var hasPlayer: Bool {
        guard let pc, pc.isConnected else { return false }
        return showsMedia && (!pc.players.isEmpty || pc.deckState != nil && pc.canUse("media.pc_audio"))
    }

    @ViewBuilder private var player: some View {
        if let pc {
            VStack(spacing: NLSpace.xs) {
                if !pc.players.isEmpty { NowPlaying(pc: pc, isCompact: true) }
                if pc.canUse("media.pc_audio"), pc.deckState != nil { VStack(spacing: 0) { VolumeRow(pc: pc, openOutputs: openOutputs) }.nlCardBackground() }
            }
        }
    }

    private var actions: some View {
        VStack(spacing: NLSpace.xs) {
            if let pc {
                if pc.isConnected {
                    HStack(spacing: NLSpace.xs) {
                        tile(String(localized: "remote.title", defaultValue: "Remote"), .remote, "remote", openRemote)
                        tile(String(localized: "deck.title", defaultValue: "Deck"), .deck, "deck", openDeck)
                        if pc.canBeUnlocked {
                            tile(PC.unlockTitle, .unlock, "unlock") { Task { await model.unlock(pc.id) } }
                        } else if PowerAction.lock.isOffered(by: pc) {
                            tile(PowerAction.lock.title, .lock, "lock") {
                                let id = pc.id
                                Task { await model.perform(pc: id) { try await PowerAction.lock.run($0, id) } }
                            }
                        }
                    }
                } else if pc.canWake {
                    NLButton(String(localized: "desk.wake", defaultValue: "Wake \(pc.name)"), icon: .wake, isLoading: isWaking, fills: true) {
                        isWaking = true
                        Task {
                            await model.wake(pc.id)
                            try? await Task.sleep(for: .seconds(4))
                            isWaking = false
                        }
                    }
                    .accessibilityIdentifier("desk.wake")
                }
            }
            HStack(spacing: NLSpace.xs) {
                tile(String(localized: "desk.night", defaultValue: "Night"), .sleep, "night", isOn: isNight, toggleNight)
                tile(String(localized: "desk.tasks", defaultValue: "Tasks"), .tasks, "tasks", openTasks)
                tile(String(localized: "desk.customize", defaultValue: "Customize"), .tune, "style", openStyle)
                tile(String(localized: "desk.leave", defaultValue: "Leave"), .close, "leave", leave)
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
    }

    private func tile(_ title: String, _ icon: NLIcon, _ id: String, isOn: Bool = false, _ action: @escaping () -> Void) -> some View {
        DeskButton(title: title, icon: icon, isOn: isOn, action: action).accessibilityIdentifier("desk.\(id)")
    }
}

private struct DeskButton: View {
    let title: String
    let icon: NLIcon
    let isOn: Bool
    let action: () -> Void
    @Environment(\.nlTheme) private var theme

    var body: some View {
        let ink = theme.ink(.card)
        Button(action: action) {
            VStack(spacing: NLSpace.xxs) {
                NLIconView(icon)
                NLText(title, .caption).lineLimit(1).minimumScaleFactor(0.75)
            }
            .foregroundStyle(isOn ? theme.colors.onPrimary : ink.text)
            .frame(maxWidth: .infinity, minHeight: 58)
            .background(isOn ? theme.colors.primary : theme.colors.card, in: .rect(cornerRadius: min(theme.shape.tile, 18)))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}
