// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import QuickLook
import QuickLookThumbnailing
import SwiftUI
import UIKit

/// The chat with one PC: notes typed on either side, with the links and files sent between the
/// two among them. Oldest at the top.
struct ChatScreen: View {
    let pcID: String

    init(pcID: String) { self.pcID = pcID }

    @Environment(AppModel.self) private var model
    @Environment(\.nlTheme) private var theme
    @State private var items: [ChatItem] = []
    @State private var hasMore = false
    @State private var isLoaded = false
    @State private var limit = Self.step
    @State private var draft = ChatDraft()
    @State private var isSending = false
    @State private var isTooOld = false
    @State private var isAtEnd = true
    @State private var hasNewBelow = false
    @State private var position = ScrollPosition(edge: .bottom)
    @State private var deleting: ChatItem?
    @State private var asksClear = false
    @State private var preview: URL?
    @State private var message: NLMessage?
    @FocusState private var isWriting: Bool
    @Environment(\.dynamicTypeSize) private var typeSize

    private static let step = 100
    private let move = ChatMove.shared

    private struct ReadKey: Hashable {
        var revision: Int
        var limit: Int
        var paused: Set<String>
    }

    var body: some View {
        let pc = model.pc(pcID)
        let name = pc?.name ?? ""
        notes(pc)
            .safeAreaInset(edge: .bottom, spacing: 0) { if let pc { composer(pc) } }
            .nlPage()
            .nlTitle(String(localized: "chat.title", defaultValue: "Chat"))
            .toolbar {
                if items.contains(where: { $0.noteID != nil }) {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Button(String(localized: "chat.clear", defaultValue: "Clear chat"), systemImage: NLIcon.delete.systemName, role: .destructive) { asksClear = true }
                        } label: {
                            Label(String(localized: "history.more", defaultValue: "More"), systemImage: NLIcon.more.systemName)
                        }
                    }
                }
            }
            .task(id: ReadKey(revision: model.timelineRevision &+ model.chatRevision &+ model.queueRevision, limit: limit, paused: paused)) { await read() }
            .onAppear { move.attach(model) }
            .nlToast($message)
            .quickLookPreview($preview)
            .nlConfirm(
                String(localized: "chat.delete_ask", defaultValue: "Delete this note?"),
                message: deletes(deleting, on: name, isConnected: pc?.isConnected == true),
                button: HistoryActions.delete,
                isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })
            ) { if let deleting { delete(deleting) } }
            .nlConfirm(
                String(localized: "chat.clear_ask", defaultValue: "Clear this chat?"),
                message: clears,
                button: String(localized: "history.clear", defaultValue: "Clear"),
                isPresented: $asksClear
            ) { clear() }
    }

    // MARK: The notes

    @ViewBuilder
    private func notes(_ pc: PC?) -> some View {
        if isLoaded, items.isEmpty {
            ScrollView {
                NLEmpty(String(localized: "chat.empty", defaultValue: "Notes to yourself, on both screens."), icon: .chat)
                    .accessibilityIdentifier("chat.empty")
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollDismissesKeyboard(.interactively)
        } else {
            ScrollView {
                LazyVStack(spacing: NLSpace.xs) {
                    if hasMore {
                        NLButton(String(localized: "chat.earlier", defaultValue: "Earlier notes"), kind: .plain, size: .compact) { limit += Self.step }
                    }
                    ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                        if ChatItem.startsDay(items, index) { day(item.timestamp) }
                        Bubble(
                            item: item, pcName: pc?.name ?? "", progress: progress(item), preview: $preview,
                            retry: { retry(item) }, cancel: { cancel(item, file: $0) }
                        )
                            .contextMenu { menu(item, pc) }
                            .accessibilityIdentifier("chat.\(item.id)")
                    }
                }
                .padding(.horizontal, NLSpace.page)
                .padding(.vertical, NLSpace.sm)
            }
            .defaultScrollAnchor(.bottom)
            .scrollPosition($position)
            .scrollDismissesKeyboard(.interactively)
            .onScrollGeometryChange(for: Bool.self) { space in
                space.contentOffset.y + space.containerSize.height >= space.contentSize.height + space.contentInsets.bottom - 80
            } action: { _, atEnd in
                isAtEnd = atEnd
                if atEnd { hasNewBelow = false }
            }
            .overlay(alignment: .bottom) {
                if hasNewBelow {
                    NLButton(String(localized: "chat.new_below", defaultValue: "New notes"), icon: .arrowDown, size: .compact) { scrollToEnd() }
                        .padding(.bottom, NLSpace.xs)
                        .transition(.opacity)
                }
            }
            .nlAnimation(.fade, value: hasNewBelow)
        }
    }

    private func day(_ timestamp: Int64) -> some View {
        NLText(HistoryText.day(timestamp), .label)
            .foregroundStyle(theme.colors.textSecondary)
            .padding(.top, NLSpace.sm)
            .accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder
    private func menu(_ item: ChatItem, _ pc: PC?) -> some View {
        switch item.content {
        case let .note(noteID, text):
            Button(HistoryActions.copy, systemImage: NLIcon.copy.systemName) { UIPasteboard.general.string = text }
            if item.state == .failed {
                Button(ChatWords.retry, systemImage: NLIcon.retry.systemName) { retry(item) }
            }
            if !item.incoming, pc?.isConnected == true || item.state != .sent {
                Button(String(localized: "chat.edit", defaultValue: "Edit"), systemImage: NLIcon.edit.systemName) {
                    draft = ChatDraft(text: text, editing: noteID, editsUnsent: item.state != .sent)
                    isWriting = true
                }
            }
            Button(HistoryActions.delete, systemImage: NLIcon.delete.systemName, role: .destructive) { deleting = item }
        case let .link(url):
            Button(HistoryActions.copy, systemImage: NLIcon.copy.systemName) { UIPasteboard.general.url = url }
            ShareLink(item: url)
            removeButton(item)
        case let .file(_, target, _, _):
            if let file = HistoryFiles.url(target) { ShareLink(item: file) }
            if let queued = item.queued {
                if case .failed = queued.state {
                    Button(ChatWords.retry, systemImage: NLIcon.retry.systemName) { retry(item) }
                    Button(ChatWords.dismiss, systemImage: NLIcon.close.systemName, role: .destructive) { cancel(item, file: nil) }
                } else {
                    Button(ChatWords.cancel, systemImage: NLIcon.close.systemName, role: .destructive) { cancel(item, file: nil) }
                }
            } else {
                removeButton(item)
            }
        }
    }

    private func removeButton(_ item: ChatItem) -> some View {
        Button(String(localized: "chat.remove", defaultValue: "Remove from chat"), systemImage: NLIcon.remove.systemName, role: .destructive) {
            let entry = item.entryID
            Task { await model.perform { _ = try $0.deleteTimelineEntry(id: entry) } }
        }
    }

    // MARK: Writing

    private func composer(_ pc: PC) -> some View {
        // A PC whose app is too old says so in what it offers, or by turning a note down.
        let isTooOld = isTooOld || (pc.isConnected && !pc.offers("chat.messages"))
        return VStack(alignment: .leading, spacing: NLSpace.xs) {
            if isTooOld {
                line(String(localized: "chat.too_old", defaultValue: "Update NectarLink on \(pc.name) to send notes."))
            } else if !pc.isConnected, draft.editing != nil, !draft.editsUnsent {
                // It has that note: only this iPhone's copy would change.
                line(String(localized: "chat.edit_offline", defaultValue: "Connect to \(pc.name) to change it.", comment: "A PC's name; it is the note."))
            } else if !pc.isConnected {
                line(String(localized: "chat.offline", defaultValue: "Sends when \(pc.name) is back."))
                    .accessibilityIdentifier("chat.offline")
            }
            if draft.editing != nil {
                HStack {
                    line(String(localized: "chat.editing", defaultValue: "Changing a note"))
                    Spacer()
                    NLButton(String(localized: "chat.cancel_edit", defaultValue: "Cancel"), kind: .plain, size: .compact) { draft = ChatDraft() }
                }
            }
            if draft.charactersOver > 0 {
                NLErrorLine(String(localized: "chat.too_long", defaultValue: "Too long by \(draft.charactersOver) characters."))
            }
            HStack(alignment: .bottom, spacing: NLSpace.xs) {
                ChatAttachMenu(pc: pc).disabled(draft.editing != nil)
                field(pc)
                NLIconButton(
                    draft.editing == nil ? .send : .check,
                    label: draft.editing == nil
                        ? String(localized: "chat.send", defaultValue: "Send")
                        : String(localized: "chat.save", defaultValue: "Save"),
                    kind: .primary, isLoading: isSending
                ) { send(pc) }
                .disabled(!draft.canGo(isConnected: pc.isConnected) || isTooOld)
                .accessibilityIdentifier("chat.send")
            }
        }
        .padding(.horizontal, NLSpace.page)
        .padding(.vertical, NLSpace.xs)
        .background(theme.colors.page)
        .overlay(alignment: .top) { NLDivider() }
    }

    private func line(_ text: String) -> some View {
        NLText(text, .footnote).foregroundStyle(theme.colors.textSecondary)
    }

    private func field(_ pc: PC) -> some View {
        let shape = RoundedRectangle(cornerRadius: theme.shape.tile, style: .continuous)
        let prompt = String(localized: "chat.prompt", defaultValue: "Note to \(pc.name)")
        // A prompt never wraps. At the largest sizes the PC's name would be cut, and it's in the title.
        let shownPrompt = typeSize.isAccessibilitySize ? String(localized: "chat.prompt_short", defaultValue: "Note") : prompt
        return TextField(text: $draft.text, prompt: Text(verbatim: shownPrompt).foregroundStyle(theme.colors.textSecondary), axis: .vertical) {
            Text(verbatim: prompt)
        }
        .lineLimit(1...6)
        .focused($isWriting)
        .foregroundStyle(theme.colors.text)
        .padding(.horizontal, NLSpace.sm)
        .padding(.vertical, NLSpace.xs + 2)
        .frame(minHeight: NLSpace.target)
        .background { shape.fill(theme.colors.card) }
        .overlay { shape.strokeBorder(isWriting ? theme.colors.primary : theme.colors.line, lineWidth: isWriting ? 2 : 1).allowsHitTesting(false) }
        .accessibilityIdentifier("chat.field")
    }

    // MARK: What it does

    private func scrollToEnd() {
        hasNewBelow = false
        withAnimation { position.scrollTo(edge: .bottom) }
    }

    private func send(_ pc: PC) {
        let text = draft.note
        guard draft.canGo(isConnected: pc.isConnected), !isSending else { return }
        let id = pc.id
        isSending = true
        let editing = draft.editing
        Task {
            defer { isSending = false }
            // What's left from before goes first, in the order it was written.
            await move.finish(model)
            do {
                // Kept on this iPhone once this returns, and sent now or when the PC is back.
                try await model.attempt { node in
                    if let editing {
                        try await node.editChat(id: id, noteId: editing, text: text)
                    } else {
                        _ = try await node.sendChat(id: id, text: text)
                    }
                }
                draft.arrived(text)
            } catch NectarlinkError.Unsupported {
                isTooOld = true
            } catch {
                model.report(error, pc: id)
            }
        }
    }

    /// How far files got that are on their way, 0 to 1.
    private func progress(_ item: ChatItem) -> Double? {
        guard let id = item.queued?.id, let transfer = model.transfers.first(where: { $0.id == id }), transfer.status != .waiting else { return nil }
        return transfer.fraction
    }

    /// The transfers someone paused.
    private var paused: Set<String> {
        Set(model.transfers.filter { $0.deviceId == pcID && $0.status == .paused }.map(\.id))
    }

    /// Lets a note or files that couldn't go wait to go out again.
    private func retry(_ item: ChatItem) {
        let id = pcID
        Task {
            do {
                try await model.attempt { node in
                    if let noteID = item.noteID {
                        try node.retryChat(id: id, noteId: noteID)
                    } else if let queued = item.queued {
                        _ = try node.retryQueueItem(id: queued.id)
                    }
                }
            } catch NectarlinkError.NotFound {
                // Sent or deleted already: the next read shows that.
            } catch {
                model.report(error, pc: id)
            }
            await read()
        }
    }

    /// Cancels the file at `index` of a send that waits, or all of it.
    private func cancel(_ item: ChatItem, file index: Int?) {
        guard let queued = item.queued else { return }
        let id = pcID
        if let index, !queued.files.indices.contains(index) { return }
        Task {
            do {
                let isDone = try await model.attempt { node -> Bool in
                    guard let index else { return try node.cancelQueueItem(id: queued.id) }
                    return try node.cancelQueuedFile(id: queued.id, index: UInt32(index), name: queued.files[index])
                }
                // It began since the list was drawn.
                if !isDone, index != nil { message = NLMessage(ChatWords.tooLate) }
            } catch {
                model.report(error, pc: id)
            }
            await read()
        }
    }

    private func deletes(_ item: ChatItem?, on name: String, isConnected: Bool) -> String {
        if let item, item.state != .sent {
            return String(localized: "chat.delete_waiting", defaultValue: "\(name) doesn't have it yet, and won't get it.", comment: "A PC's name; it is the note.")
        }
        return isConnected
            ? String(localized: "chat.delete_both", defaultValue: "It's deleted on \(name) too.")
            : String(localized: "chat.delete_here", defaultValue: "\(name) is offline, so it stays there.")
    }

    private var clears: String {
        let why = String(localized: "chat.clear_why", defaultValue: "The notes are deleted on this iPhone. Your PC keeps its own, and files stay.")
        guard items.contains(where: { $0.state != .sent }) else { return why }
        return why + "\n" + String(localized: "chat.clear_waiting", defaultValue: "Notes that still wait won't be sent.")
    }

    private func delete(_ item: ChatItem) {
        guard let noteID = item.noteID else { return }
        if draft.editing == noteID { draft = ChatDraft() }
        let id = pcID
        Task {
            do {
                try await model.attempt { try await $0.deleteChat(id: id, noteId: noteID) }
            } catch NectarlinkError.NotFound {
                // Already gone: the next read shows that.
            } catch {
                model.report(error, pc: id)
            }
            await read()
        }
    }

    private func clear() {
        let id = pcID
        if draft.editing != nil { draft = ChatDraft() }
        Task {
            await model.perform(pc: id) { try $0.clearChatNotes(deviceId: id) }
            await read()
        }
    }

    private func read() async {
        let (id, limit) = (pcID, limit)
        // The queue first: what goes in between is in the timeline then, and in neither the other way round.
        let read = try? await model.attempt { node in
            let queue = try node.sendQueue(peerId: id)
            let newest = try ChatItem.newest(ChatItem.kinds.map { try Self.newest(node, $0, pc: id, limit: limit) }, limit: limit)
            return (entries: newest.entries, more: newest.more, queue: queue)
        }
        guard let read, !Task.isCancelled else { return }
        let before = items.last
        let new = ChatItem.list(read.entries, queue: read.queue, paused: paused, pc: id)
        let arrival = isLoaded ? ChatArrival(before: before, newest: new.last, items: new, atEnd: isAtEnd) : .stay
        items = new
        hasMore = read.more
        isLoaded = true
        draft.keepUp(with: new)
        switch arrival {
        case .follow: scrollToEnd()
        case .tell: hasNewBelow = true
        case .stay: break
        }
        if let last = new.last, arrival != .stay, last.incoming, case let .note(_, text) = last.content {
            AccessibilityNotification.Announcement(text).post()
        }
    }

    /// One kind's newest `limit` entries with this PC. The core gives at most 250 at once.
    nonisolated private static func newest(_ node: NectarlinkNode, _ kind: TimelineKind, pc: String, limit: Int) throws -> (entries: [TimelineEntry], more: Bool) {
        var entries: [TimelineEntry] = []
        var more = true
        while more, entries.count < limit {
            let page = try node.timelinePage(
                kind: kind, deviceId: pc, search: nil, offset: UInt32(entries.count), limit: UInt32(min(250, limit - entries.count))
            )
            entries += page.items
            more = page.hasMore && !page.items.isEmpty
        }
        return (entries, more)
    }
}

/// Photos or files to this PC, through the send sheets.
private struct ChatAttachMenu: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router

    var body: some View {
        Menu {
            Button(String(localized: "chat.attach_photos", defaultValue: "Photos and videos"), systemImage: NLIcon.photos.systemName) { attach(.sendPhotos) }
            Button(String(localized: "chat.attach_files", defaultValue: "Files"), systemImage: NLIcon.files.systemName) { attach(.sendFiles) }
        } label: {
            NLIconView(.add).frame(width: NLSpace.target, height: NLSpace.target).contentShape(.rect)
        }
        .accessibilityLabel(String(localized: "chat.attach", defaultValue: "Attach"))
        .accessibilityIdentifier("chat.attach")
    }

    private func attach(_ sheet: Router.Sheet) {
        // The sheets send to the PC in use.
        model.select(pc.id)
        router.sheet = sheet
    }
}

/// Round, with a small corner towards whoever wrote it.
private struct BubbleShape: ViewModifier {
    let isMine: Bool
    @Environment(\.nlTheme) private var theme

    func body(content: Content) -> some View {
        let large = theme.look == .graphite ? 4.0 : 20.0
        let small = theme.look == .graphite ? 4.0 : 6.0
        let shape = UnevenRoundedRectangle(
            topLeadingRadius: large, bottomLeadingRadius: isMine ? large : small,
            bottomTrailingRadius: isMine ? small : large, topTrailingRadius: large, style: .continuous
        )
        content
            .foregroundStyle(isMine ? theme.colors.onTile : theme.colors.text)
            .background(isMine ? theme.colors.tile : theme.colors.card, in: shape)
            .overlay { shape.strokeBorder(theme.colors.line, lineWidth: theme.look == .graphite ? 1 : 0) }
            .contentShape(.contextMenuPreview, shape)
            .contentShape(shape)
            .frame(maxWidth: 480, alignment: isMine ? .trailing : .leading)
            .padding(isMine ? .leading : .trailing, 48)
            .frame(maxWidth: .infinity, alignment: isMine ? .trailing : .leading)
    }
}

/// Words several parts of the chat have.
private enum ChatWords {
    static var retry: String { String(localized: "transfer.retry", defaultValue: "Try again") }
    static var cancel: String { String(localized: "transfer.cancel", defaultValue: "Cancel") }
    static var cancelAll: String { String(localized: "chat.cancel_all", defaultValue: "Cancel all", comment: "Files that wait to be sent.") }
    static var dismiss: String { String(localized: "transfer.dismiss", defaultValue: "Take off the list") }
    static var tooLate: String {
        String(localized: "chat.cancel_too_late", defaultValue: "These files are already on their way. Cancel stops them all.")
    }
    static func waiting(_ pc: String) -> String { String(localized: "chat.waiting", defaultValue: "Waiting for \(pc)") }
    static var notSent: String { String(localized: "chat.not_sent", defaultValue: "Not sent") }
    static func cancel(_ name: String) -> String { String(localized: "transfer.cancel_named", defaultValue: "Cancel \(name)") }
}

private struct Bubble: View {
    let item: ChatItem
    let pcName: String
    /// How far files got that are on their way, 0 to 1.
    let progress: Double?
    @Binding var preview: URL?
    let retry: () -> Void
    /// Cancels the file at that place of a send that waits, or all of it.
    let cancel: (Int?) -> Void
    @State private var showsAll = false
    @Environment(\.openURL) private var openURL
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let isMine = !item.incoming
        content
            .modifier(BubbleShape(isMine: isMine))
            // Buttons of its own have to stay reachable one by one.
            .accessibilityElement(children: item.queued == nil && item.state != .failed ? .combine : .contain)
            .accessibilityLabel(spoken)
    }

    /// What's said besides the time: that it waits, how far it got, or why it didn't go.
    private var standing: (icon: NLIcon, text: String)? {
        if let queued = item.queued {
            return switch queued.state {
            case .waiting: (.waiting, ChatWords.waiting(pcName))
            case .sending: (.send, percent.map { "\(TransferWords.heading(incoming: false, pc: pcName)) · \($0)" } ?? TransferWords.heading(incoming: false, pc: pcName))
            case .paused: (.pause, String(localized: "transfer.paused", defaultValue: "Paused · \(percent ?? HistoryText.size(size))"))
            case let .failed(reason): (.warning, QueueWords.reason(reason, pc: pcName))
            }
        }
        return switch item.state {
        case .sent: nil
        case .waiting: (.waiting, ChatWords.waiting(pcName))
        case .failed: (.warning, ChatWords.notSent)
        }
    }

    private var percent: String? { progress.map { $0.formatted(.percent.precision(.fractionLength(0))) } }
    private var size: UInt64 { if case let .file(_, _, size, _) = item.content { size } else { 0 } }

    private var time: String { HistoryText.time(item.timestamp) }

    private var spoken: String {
        let text = switch item.content {
        case let .note(_, text): text
        case let .link(url): url.absoluteString
        case let .file(name, _, size, _): size > 0 ? "\(name), \(HistoryText.size(size))" : name
        }
        guard !item.incoming else { return String(localized: "chat.spoken_theirs", defaultValue: "\(pcName), \(time): \(text)") }
        let mine = String(localized: "chat.spoken_mine", defaultValue: "You, \(time): \(text)")
        return standing.map { "\(mine). \($0.text)" } ?? mine
    }

    @ViewBuilder private var content: some View {
        switch item.content {
        case let .note(_, text):
            VStack(alignment: .trailing, spacing: 2) {
                Text(verbatim: text).font(.body).textSelection(.disabled)
                stamp
                if item.state == .failed {
                    NLButton(ChatWords.retry, icon: .retry, kind: .plain, size: .compact, action: retry).accessibilityIdentifier("chat.retry")
                }
            }
            .padding(.horizontal, NLSpace.sm + 2)
            .padding(.vertical, NLSpace.xs)
        case let .link(url):
            Button { openURL(url) } label: {
                row(.link, url.host() ?? url.absoluteString, detail: url.absoluteString)
            }
            .buttonStyle(.plain)
        case let .file(name, target, size, _):
            let file = HistoryFiles.url(target)
            VStack(alignment: .leading, spacing: 0) {
                Button { if let file { preview = file } } label: {
                    VStack(alignment: .leading, spacing: 0) {
                        if let file, [.picture, .video].contains(FileLook(name: name)) { FileThumbnail(url: file) }
                        row(
                            FileLook(name: name).icon, name,
                            detail: file == nil && item.incoming
                                ? String(localized: "chat.file_gone", defaultValue: "Not on this iPhone any more")
                                : size > 0 ? HistoryText.size(size) : nil
                        )
                    }
                }
                .buttonStyle(.plain)
                .allowsHitTesting(file != nil)
                if let queued = item.queued { waiting(queued, name) }
            }
        }
    }

    /// What can be done about files that still have to go: each by itself while that's possible.
    @ViewBuilder
    private func waiting(_ queued: QueuedSend, _ name: String) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(queued.files.prefix(showsAll ? queued.files.count : Self.shownAtFirst).enumerated()), id: \.offset) { index, file in
                HStack(spacing: NLSpace.xs) {
                    NLText(file, .footnote, isName: true).lineLimit(typeSize.isAccessibilitySize ? 3 : 1).truncationMode(.middle)
                    Spacer(minLength: 0)
                    NLIconButton(.close, label: ChatWords.cancel(file)) { cancel(index) }
                        .accessibilityIdentifier("chat.cancel_file.\(index)")
                }
                .padding(.leading, NLSpace.sm + 2)
            }
            if !showsAll, queued.files.count > Self.shownAtFirst {
                NLButton(
                    String(localized: "home.show_more", defaultValue: "Show \(queued.files.count - Self.shownAtFirst) more"), kind: .plain, size: .compact
                ) { showsAll = true }
            }
            if case .failed = queued.state {
                NLButton(ChatWords.retry, icon: .retry, kind: .plain, size: .compact, action: retry).accessibilityIdentifier("chat.retry")
            } else {
                NLButton(queued.count > 1 ? ChatWords.cancelAll : ChatWords.cancel, icon: .close, kind: .plain, size: .compact) { cancel(nil) }
                    .accessibilityLabel(ChatWords.cancel(name))
                    .accessibilityIdentifier("chat.cancel")
            }
        }
        .padding(.horizontal, NLSpace.xs)
        .padding(.bottom, NLSpace.xs)
    }

    private static let shownAtFirst = 4

    @ViewBuilder private var stamp: some View {
        if let standing {
            HStack(alignment: .firstTextBaseline, spacing: NLSpace.xxs) {
                NLIconView(standing.icon, .small)
                NLText("\(standing.text) · \(time)", .caption)
            }
            .opacity(0.86)
        } else {
            NLText(time, .caption).opacity(0.72)
        }
    }

    private func row(_ icon: NLIcon, _ title: String, detail: String?) -> some View {
        HStack(alignment: .top, spacing: NLSpace.xs) {
            NLIconView(icon)
            VStack(alignment: .leading, spacing: 2) {
                NLText(title, .callout, isName: true).lineLimit(typeSize.isAccessibilitySize ? 6 : 2).truncationMode(.middle)
                // At the largest text sizes the time goes under the rest, so neither is squeezed.
                (typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2)) : AnyLayout(HStackLayout(spacing: NLSpace.xs))) {
                    if let detail { NLText(detail, .caption, isName: true).lineLimit(typeSize.isAccessibilitySize ? 3 : 1).truncationMode(.middle).opacity(0.72) }
                    stamp
                }
            }
        }
        .padding(.horizontal, NLSpace.sm + 2)
        .padding(.vertical, NLSpace.xs + 2)
    }
}

/// A picture's or video's look, made by iOS from the file.
private struct FileThumbnail: View {
    let url: URL
    @Environment(\.displayScale) private var scale
    @State private var image: UIImage?

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
            } else {
                Color.clear.frame(width: 160, height: 120)
            }
        }
        .frame(maxWidth: 260, maxHeight: 260)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .padding([.horizontal, .top], NLSpace.xxs)
        .accessibilityHidden(true)
        .task(id: url) {
            let request = QLThumbnailGenerator.Request(
                fileAt: url, size: CGSize(width: 260, height: 260), scale: scale, representationTypes: .thumbnail
            )
            let made = try? await QLThumbnailGenerator.shared.generateBestRepresentation(for: request)
            if !Task.isCancelled { image = made?.uiImage }
        }
    }
}
