// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import QuickLook
import SwiftUI
import UIKit

/// Everything that moved between the devices, newest first.
struct TimelineScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.openURL) private var openURL
    @State private var list = TimelineModel()
    @State private var revealed: Set<Int64> = []
    @State private var asksClear = false
    @State private var preview: URL?
    @State private var message: NLMessage?

    private struct ReadKey: Hashable {
        var filter: TimelineModel.Filter
        var revision: Int
    }

    var body: some View {
        List {
            // Over the list and not a row of it: a row cuts its corners round, and the first chip's with them.
            if !isBare { Section {} header: { filters.textCase(nil) } }
            if list.entries.isEmpty {
                if let loaded = list.loaded {
                    NLEmpty(emptyText(loaded), icon: .timeline)
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                        .accessibilityIdentifier("timeline.empty")
                }
            } else {
                ForEach(list.days()) { day in
                    Section {
                        ForEach(day.entries, id: \.id) { entry in row(entry) }
                    } header: {
                        // Its own inset is enough: the list would add another.
                        NLSectionTitle(day.title).listRowInsets(.horizontal, 0)
                    }
                }
                if list.hasMore {
                    // Reads on by itself when it comes into view.
                    HStack { Spacer(); NLSpinner(); Spacer() }
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                        .id(list.entries.count)
                        .task { await list.readMore(page) }
                }
            }
        }
        .nlList()
        // Clear of the bar, which blurs what's right under it.
        .contentMargins(.top, NLSpace.md, for: .scrollContent)
        .nlTitle("Timeline")
        .searches($list.filter.search, if: !isBare)
        .toolbar {
            if list.entries.contains(where: { $0.kind != .message }) {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button(String(localized: "timeline.clear", defaultValue: "Clear all"), systemImage: NLIcon.delete.systemName, role: .destructive) { asksClear = true }
                    } label: {
                        Label(String(localized: "history.more", defaultValue: "More"), systemImage: NLIcon.more.systemName)
                    }
                }
            }
        }
        .nlConfirm(
            String(localized: "timeline.clear_ask", defaultValue: "Clear the Timeline?"),
            message: String(localized: "timeline.clear_why", defaultValue: "The list on this iPhone is cleared. Files stay where they are, and chat notes stay in their chats."),
            button: String(localized: "history.clear", defaultValue: "Clear"),
            isPresented: $asksClear
        ) { Task { await model.perform { try $0.clearTimeline() } } }
        .quickLookPreview($preview)
        .nlToast($message)
        .task(id: ReadKey(filter: list.filter, revision: model.timelineRevision)) { await list.read(page) }
    }

    /// Nothing ever moved between the devices: then there's nothing to search or sort either.
    /// Not before that's known, or the search would come in late and push the page under the bar.
    private var isBare: Bool { list.entries.isEmpty && list.filter.isEverything && list.loaded?.isEverything == true }

    private var page: TimelineModel.Page {
        let model = model
        return { filter, offset in
            try? await model.attempt {
                try $0.timelinePage(kind: filter.kind, deviceId: filter.pc, search: filter.query, offset: offset, limit: TimelineModel.pageSize)
            }
        }
    }

    private func emptyText(_ filter: TimelineModel.Filter) -> String {
        if filter.isEverything { return String(localized: "timeline.empty", defaultValue: "What you send and receive shows here.") }
        if let query = filter.query { return String(localized: "history.no_match", defaultValue: "Nothing matches “\(query)”.") }
        return String(localized: "timeline.none_of_kind", defaultValue: "Nothing of this kind yet.")
    }

    // MARK: Filters

    private struct Kind: Identifiable {
        let kind: TimelineKind?
        let id: String
    }

    private static let kinds = [
        Kind(kind: nil, id: "all"), Kind(kind: .file, id: "files"), Kind(kind: .clip, id: "clips"),
        Kind(kind: .link, id: "links"), Kind(kind: .photo, id: "photos"), Kind(kind: .message, id: "notes"),
    ]

    private static func name(of kind: TimelineKind?) -> String {
        switch kind {
        case .file: String(localized: "timeline.files", defaultValue: "Files")
        case .clip: String(localized: "timeline.clips", defaultValue: "Clips")
        case .link: String(localized: "timeline.links", defaultValue: "Links")
        case .photo: String(localized: "timeline.photos", defaultValue: "Photos")
        case .message: String(localized: "timeline.notes", defaultValue: "Notes")
        case .recording: String(localized: "timeline.recordings", defaultValue: "Recordings")
        case .session: String(localized: "timeline.sessions", defaultValue: "Sessions")
        case nil: String(localized: "timeline.all", defaultValue: "All")
        }
    }

    private var filters: some View {
        VStack(alignment: .leading, spacing: NLSpace.xxs) {
            chips {
                ForEach(Self.kinds) { item in
                    ChoiceChip(Self.name(of: item.kind), isChosen: list.filter.kind == item.kind) { list.filter.kind = item.kind }
                        .accessibilityIdentifier("timeline.kind.\(item.id)")
                }
            }
            if model.pcs.count > 1 {
                chips {
                    ChoiceChip(String(localized: "timeline.all_pcs", defaultValue: "All PCs"), isChosen: list.filter.pc == nil) { list.filter.pc = nil }
                    ForEach(model.pcs) { pc in
                        ChoiceChip(pc.name, isChosen: list.filter.pc == pc.id, isName: true) { list.filter.pc = pc.id }
                    }
                }
            }
        }
        .listRowInsets(EdgeInsets())
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
    }

    private func chips(@ViewBuilder _ content: () -> some View) -> some View {
        ScrollView(.horizontal) { HStack(spacing: NLSpace.xs, content: content) }
            .scrollIndicators(.hidden)
            .scrollClipDisabled()
    }

    // MARK: Rows

    private func row(_ entry: TimelineEntry) -> some View {
        let isSecret = entry.looksSecret
        let isConcealed = isSecret && !revealed.contains(entry.id)
        let file = entry.isFile ? HistoryFiles.url(entry.target) : nil
        return Button {
            tap(entry, isConcealed: isConcealed, file: file)
        } label: {
            HistoryRow(
                icon: entry.icon,
                title: isConcealed ? HistoryText.hidden : entry.shownTitle,
                meta: entry.meta(dayShown: true, concealed: isConcealed),
                titleLines: entry.kind == .clip || entry.kind == .message ? 3 : 2,
                pictureID: entry.isPictureClip && entry.clipAvailable ? entry.refId : nil
            )
        }
        .buttonStyle(.plain)
        .nlListRow()
        .accessibilityIdentifier("timeline.entry.\(entry.id)")
        .contextMenu { menu(entry, isSecret: isSecret, isConcealed: isConcealed, file: file) }
        .swipeActions(edge: .trailing) {
            Button(Self.remove, systemImage: NLIcon.delete.systemName, role: .destructive) { delete(entry) }
        }
    }

    private static var remove: String { String(localized: "timeline.remove", defaultValue: "Remove") }
    private static var open: String { String(localized: "timeline.open", defaultValue: "Open") }

    /// What a tap is most likely for.
    private func tap(_ entry: TimelineEntry, isConcealed: Bool, file: URL?) {
        if isConcealed {
            revealed.insert(entry.id)
        } else if let file {
            preview = file
        } else if entry.kind == .link {
            open(entry)
        } else if entry.kind == .message, model.pc(entry.deviceId) != nil {
            router.open(.chat(entry.deviceId))
        } else if entry.kind == .clip, entry.clipAvailable || !entry.isPictureClip {
            copy(entry)
        }
    }

    @ViewBuilder
    private func menu(_ entry: TimelineEntry, isSecret: Bool, isConcealed: Bool, file: URL?) -> some View {
        if let file {
            Button(Self.open, systemImage: NLIcon.reveal.systemName) { preview = file }
            ShareLink(item: file)
        }
        if entry.kind == .link {
            Button(Self.open, systemImage: NLIcon.open.systemName) { open(entry) }
        }
        if isSecret {
            Button(isConcealed ? HistoryActions.show : HistoryActions.hide, systemImage: (isConcealed ? NLIcon.reveal : .conceal).systemName) {
                if isConcealed { revealed.insert(entry.id) } else { revealed.remove(entry.id) }
            }
        }
        if [.clip, .link, .message].contains(entry.kind) {
            Button(HistoryActions.copy, systemImage: NLIcon.copy.systemName) { copy(entry) }
        }
        if let pc = model.pc(entry.deviceId), entry.kind == .link || (entry.kind == .clip && entry.clipAvailable) {
            Button(String(localized: "timeline.send_again", defaultValue: "Send again"), systemImage: NLIcon.send.systemName) { sendAgain(entry, to: pc) }
        }
        if entry.isPictureClip, entry.clipAvailable, let clip = entry.refId {
            Button(HistoryActions.savePicture, systemImage: NLIcon.save.systemName) {
                Task { message = await HistoryActions.savePicture(clip, model) }
            }
        }
        if entry.kind == .message, model.pc(entry.deviceId) != nil {
            Button(String(localized: "timeline.open_chat", defaultValue: "Open the chat"), systemImage: NLIcon.chat.systemName) { router.open(.chat(entry.deviceId)) }
        }
        Button(Self.remove, systemImage: NLIcon.delete.systemName, role: .destructive) { delete(entry) }
    }

    private func open(_ entry: TimelineEntry) {
        if let url = URL(string: entry.target.isEmpty ? entry.title : entry.target) { openURL(url) }
    }

    private func copy(_ entry: TimelineEntry) {
        if entry.kind == .clip, entry.clipAvailable, let clip = entry.refId {
            Task {
                if await model.perform({ try $0.copyClipboardHistory(id: clip) }) != nil { message = NLMessage(HistoryActions.copied) }
            }
        } else {
            UIPasteboard.general.string = switch entry.kind {
            case .message: entry.detail
            default: entry.target.isEmpty ? entry.title : entry.target
            }
            message = NLMessage(HistoryActions.copied)
        }
    }

    private func sendAgain(_ entry: TimelineEntry, to pc: PC) {
        let id = pc.id
        let (kind, clip, url) = (entry.kind, entry.refId, entry.target.isEmpty ? entry.title : entry.target)
        Task {
            let sent: Void? = await model.perform(pc: id) { node in
                if kind == .link {
                    try await node.openLink(id: id, url: url)
                } else if let clip {
                    try await node.resendClipboardHistory(clipId: clip, deviceId: id)
                }
            }
            if sent != nil { message = NLMessage(HistoryActions.sent(to: pc)) }
        }
    }

    private func delete(_ entry: TimelineEntry) {
        let id = entry.id
        list.remove(id)
        Task { await model.perform { _ = try $0.deleteTimelineEntry(id: id) } }
    }
}

extension View {
    /// A search field over a list that has something in it.
    @ViewBuilder
    func searches(_ text: Binding<String>, if hasSomething: Bool) -> some View {
        if hasSomething {
            searchable(text: text, prompt: Text(verbatim: String(localized: "history.search", defaultValue: "Search")))
        } else {
            self
        }
    }
}
