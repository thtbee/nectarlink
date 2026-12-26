// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkDesign
import SwiftUI

/// The to-do list: add, tick, put in order, set a time, take off.
struct DeskTasksSheet: View {
    let store: DeskTaskStore

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nlTheme) private var theme
    @State private var text = ""
    @State private var editing: DeskTask?
    @State private var tookOff = 0
    @FocusState private var isWriting: Bool

    var body: some View {
        let open = store.tasks.filter { !$0.isDone }, done = DeskTasks.ordered(store.tasks).filter(\.isDone)
        NavigationStack {
            List {
                Section {
                    HStack(spacing: NLSpace.sm) {
                        NLIconView(.add).foregroundStyle(theme.ink(.card).secondary)
                        TextField(text: $text, prompt: Text(verbatim: Self.add)) { Text(verbatim: Self.add) }
                            .focused($isWriting)
                            .submitLabel(.done)
                            .onSubmit { write() }
                            .accessibilityIdentifier("desk.add")
                    }
                } footer: {
                    NLText(String(localized: "desk.private", defaultValue: "Your tasks stay on this iPhone. They're never sent to a PC or backed up."), .footnote)
                        .foregroundStyle(theme.colors.textSecondary)
                }
                .nlListRow()
                if !open.isEmpty {
                    Section {
                        ForEach(open) { line($0) }
                            .onMove { store.move($0, to: $1) }
                            .onDelete { offsets in remove(offsets.map { open[$0].id }) }
                    }
                    .nlListRow()
                }
                if !done.isEmpty {
                    Section {
                        ForEach(done) { line($0) }.onDelete { offsets in remove(offsets.map { done[$0].id }) }
                        Button(String(localized: "desk.clear_done", defaultValue: "Take off the done ones"), role: .destructive) { remove(done.map(\.id)) }
                            .accessibilityIdentifier("desk.clear_done")
                    }
                    .nlListRow()
                }
            }
            .nlList()
            .nlTitle(String(localized: "desk.tasks", defaultValue: "Tasks"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(role: .close) { dismiss() }.accessibilityIdentifier("desk.tasks_close") }
                if !store.removed.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button(String(localized: "remote.key.undo", defaultValue: "Undo")) { store.undo() }.accessibilityIdentifier("desk.undo")
                    }
                }
            }
        }
        .sheet(item: $editing) { DeskTaskSheet(store: store, task: $0).deskSheet(theme) }
        .onAppear { isWriting = store.tasks.isEmpty }
        .sensoryFeedback(.selection, trigger: tookOff)
    }

    private static var add: String { String(localized: "desk.add", defaultValue: "Add a task") }

    private func write() {
        if store.add(text) { text = "" }
        // The keyboard stays for the next one.
        isWriting = true
    }

    private func remove(_ ids: [UUID]) {
        store.remove(Set(ids))
        tookOff += 1
    }

    private func line(_ task: DeskTask) -> some View {
        HStack(spacing: NLSpace.sm) {
            Button { store.toggle(task.id) } label: { DeskTick(isDone: task.isDone).frame(width: NLSpace.target, height: NLSpace.target).contentShape(.rect) }
                .buttonStyle(.plain)
                .accessibilityLabel(
                    task.isDone
                        ? String(localized: "desk.mark_open", defaultValue: "Mark as not done")
                        : String(localized: "desk.mark_done", defaultValue: "Mark as done")
                )
            Button { editing = task } label: {
                HStack(spacing: NLSpace.xs) {
                    NLText(task.text, .body, isName: true).strikethrough(task.isDone).opacity(task.isDone ? 0.6 : 1).frame(maxWidth: .infinity, alignment: .leading)
                    DeskDue(task: task, now: .now)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
        .listRowInsets(.leading, NLSpace.xs)
    }
}

/// One task: its words, and when to remind.
private struct DeskTaskSheet: View {
    let store: DeskTaskStore
    let task: DeskTask

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var hasTime = false
    @State private var time = Date.now
    @State private var rings = false
    @State private var mayRing = true

    var body: some View {
        NLSheet(String(localized: "desk.task", defaultValue: "Task")) {
            NLField(String(localized: "desk.task", defaultValue: "Task"), text: $text, lines: 1...4)
            NLSection(footer: note) {
                NLToggleRow(String(localized: "desk.remind", defaultValue: "Remind me"), icon: .notifications, isOn: $hasTime)
                    .accessibilityIdentifier("desk.remind")
                if hasTime {
                    DatePicker(selection: $time, in: Date.now...) { NLText(String(localized: "desk.when", defaultValue: "When"), .body) }
                        .padding(.horizontal, NLSpace.md)
                        .padding(.vertical, NLSpace.xs)
                    NLToggleRow(
                        String(localized: "desk.ring", defaultValue: "Ring until I stop it"),
                        subtitle: String(localized: "desk.ring_why", defaultValue: "Like an alarm, also while the iPhone is silent"), icon: .ring, isOn: $rings
                    )
                }
            }
        } actions: {
            NLButton(String(localized: "settings.save", defaultValue: "Save"), fills: true) { save() }
                .disabled(DeskTasks.clean(text).isEmpty)
                .accessibilityIdentifier("desk.save")
        }
        .onAppear {
            text = task.text
            hasTime = task.due != nil
            rings = task.rings
            // An hour from now, on a round number.
            let soon = Date.now.addingTimeInterval(3600)
            time = task.due?.date() ?? Date(timeIntervalSinceReferenceDate: (soon.timeIntervalSinceReferenceDate / 300).rounded() * 300)
        }
        .onChange(of: hasTime) { if hasTime { Task { if model.notifier.permission == .undecided { await model.notifier.ask() } } } }
        .onChange(of: rings) { if rings { Task { mayRing = await DeskReminders.askToRing() } } }
    }

    private var note: String? {
        guard hasTime else { return nil }
        if rings, !mayRing { return String(localized: "desk.no_ring", defaultValue: "Allow NectarLink to set alarms in iPhone Settings. Until then it's a notification.") }
        if model.notifier.permission == .refused {
            return String(localized: "desk.no_notifications", defaultValue: "Notifications are off for NectarLink in iPhone Settings, so this only shows on the clock.")
        }
        return nil
    }

    private func save() {
        store.edit(task.id, text: text, due: hasTime ? WallTime(time) : nil, rings: rings)
        dismiss()
    }
}

/// Background, clock, what shows, and night. Each change shows at once behind the sheet.
struct DeskStyleSheet: View {
    @Binding var style: DeskStyle
    let openTasks: () -> Void

    var body: some View {
        NLSheet(String(localized: "desk.customize", defaultValue: "Customize"), height: .half) {
            group(String(localized: "desk.background", defaultValue: "Background")) {
                Picker(selection: $style.background) {
                    ForEach(DeskStyle.Background.allCases, id: \.self) { Text(verbatim: name($0)).tag($0) }
                } label: { EmptyView() }
            }
            group(String(localized: "desk.clock", defaultValue: "Clock")) {
                Picker(selection: $style.face) {
                    ForEach(DeskStyle.Face.allCases, id: \.self) { Text(verbatim: name($0)).tag($0) }
                } label: { EmptyView() }
            }
            NLSection {
                NLToggleRow(
                    String(localized: "desk.stacked", defaultValue: "Hours above the minutes"),
                    subtitle: String(localized: "desk.stacked_why", defaultValue: "With the iPhone upright"), isOn: $style.isStacked
                )
                NLToggleRow(String(localized: "desk.seconds", defaultValue: "Seconds"), isOn: $style.showsSeconds)
                NLToggleRow(String(localized: "desk.date", defaultValue: "Date"), isOn: $style.showsDate)
                NLToggleRow(String(localized: "desk.battery", defaultValue: "Battery"), isOn: $style.showsBattery)
                NLToggleRow(String(localized: "desk.media", defaultValue: "What the PC plays"), isOn: $style.showsMedia)
            }
            NLSection(String(localized: "desk.list", defaultValue: "To-do list")) {
                NLRow(String(localized: "desk.open_list", defaultValue: "Open the list"), icon: .tasks, accessory: .forward, action: openTasks)
                NLToggleRow(String(localized: "desk.show_list", defaultValue: "Show it on the clock"), isOn: $style.showsTasks)
                if style.showsTasks { NLToggleRow(String(localized: "desk.hide_list", defaultValue: "Hide it at night"), isOn: $style.hidesTasksAtNight) }
                NLToggleRow(
                    String(localized: "desk.clear_daily", defaultValue: "Take off done tasks each day"),
                    subtitle: String(localized: "desk.clear_daily_why", defaultValue: "Early in the morning"), isOn: $style.clearsTasksDaily
                )
            }
            NLSection(String(localized: "desk.night", defaultValue: "Night"), footer: String(localized: "desk.night_why", defaultValue: "The screen goes as dim as it can. You can also change it by hand at any time.")) {
                NLToggleRow(String(localized: "desk.dims", defaultValue: "Dim by itself"), isOn: $style.dimsAtNight).accessibilityIdentifier("desk.dims")
                if style.dimsAtNight {
                    time(String(localized: "desk.from", defaultValue: "From"), $style.nightFrom)
                    time(String(localized: "desk.to", defaultValue: "To"), $style.nightTo)
                }
            }
        }
    }

    private func group(_ title: String, @ViewBuilder _ picker: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: NLSpace.xs) {
            NLSectionTitle(title)
            picker().pickerStyle(.segmented).accessibilityLabel(title)
        }
    }

    private func time(_ title: String, _ minute: Binding<Int>) -> some View {
        DatePicker(selection: Binding(
            get: { Calendar.current.date(bySettingHour: minute.wrappedValue / 60, minute: minute.wrappedValue % 60, second: 0, of: .now) ?? .now },
            set: { minute.wrappedValue = DeskStyle.minute(of: $0) }
        ), displayedComponents: .hourAndMinute) { NLText(title, .body) }
            .padding(.horizontal, NLSpace.md)
            .padding(.vertical, NLSpace.xs)
    }

    private func name(_ background: DeskStyle.Background) -> String {
        switch background {
        case .black: String(localized: "desk.black", defaultValue: "Black")
        case .graphite: String(localized: "desk.gray", defaultValue: "Gray")
        case .accent: String(localized: "desk.color", defaultValue: "Color")
        }
    }

    private func name(_ face: DeskStyle.Face) -> String {
        switch face {
        case .theme: String(localized: "desk.face_theme", defaultValue: "Theme")
        case .sans: String(localized: "desk.face_round", defaultValue: "Round")
        case .serif: String(localized: "desk.face_serif", defaultValue: "Serif")
        case .mono: String(localized: "desk.face_mono", defaultValue: "Even")
        }
    }
}
