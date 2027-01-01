// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkCore
import NectarlinkDesign
import QuickLook
import SwiftUI

/// A PC's shared folders: look around, open a file, download it. Every folder is a page of
/// its own, so going back works as everywhere on an iPhone.
struct PCFilesScreen: View {
    let pcID: String
    let path: String
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.nlTheme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var folder: PCFolder
    @State private var fetcher: PCFileFetcher
    @State private var center: TransferCenter
    @State private var search = ""
    @State private var preview: URL?
    @State private var message: NLMessage?

    init(pcID: String, path: String, fetcher: PCFileFetcher = .shared, center: TransferCenter = .shared) {
        self.pcID = pcID
        self.path = path
        _folder = State(initialValue: PCFolder(pc: pcID, path: path))
        _fetcher = State(initialValue: fetcher)
        _center = State(initialValue: center)
    }

    private var pc: PC? { model.pc(pcID) }
    private var pcName: String { pc?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC") }

    var body: some View {
        content
            .nlTitle(path.isEmpty ? PCFilesWords.title : PCFilesWords.folderName(path))
            .task(id: pc?.isConnected) { await folder.load(model) }
            // The page's own color lies behind the card, instead of the strip Apple would put there.
            .scrollEdgeEffectHidden(true, for: .bottom)
            .safeAreaBar(edge: .bottom, spacing: 0) { opening }
            .quickLookPreview($preview)
            .nlToast($message)
            .onChange(of: fetcher.opened) { _, url in
                // Only the page on top shows it.
                if let url, isOnTop { preview = url }
            }
            .onChange(of: preview) { was, now in
                if was != nil, now == nil { fetcher.close() }
            }
            .onChange(of: fetcher.problem) { _, problem in
                guard let problem, isOnTop else { return }
                message = NLMessage(problem, isError: true)
                fetcher.problem = nil
            }
            .onDisappear {
                // A deeper folder goes on with it; anywhere else nobody waits for it any more.
                if !isThere { fetcher.cancelOpening() }
            }
    }

    private var here: Router.Destination { .pcFiles(pc: pcID, path: path) }
    private var paths: [[Router.Destination]] { [router.homePath, router.remotePath, router.settingsPath] }
    private var isOnTop: Bool { paths.contains { $0.last == here } }
    private var isThere: Bool { paths.contains { $0.contains(here) } }

    @ViewBuilder private var content: some View {
        if let trouble = folder.trouble, folder.items == nil || trouble != .offline {
            ScrollView {
                NLEmpty(PCFilesWords.heading(trouble, pc: pcName), message: PCFilesWords.advice(trouble, pc: pcName, isAway: pc?.route?.relayed == true), icon: .folder) {
                    NLButton(String(localized: "pc.try_again", defaultValue: "Try again"), kind: .secondary, isLoading: folder.isLoading) {
                        Task { await folder.load(model) }
                    }
                    .accessibilityIdentifier("pcfiles.retry")
                }
            }
            .nlPage()
            .accessibilityIdentifier("pcfiles.trouble")
        } else if let items = folder.items {
            if items.isEmpty {
                ScrollView { NLEmpty(String(localized: "pcfiles.empty", defaultValue: "This folder is empty."), icon: .folder) }
                    .refreshable { await folder.load(model) }
                    .nlPage()
            } else {
                list
            }
        } else {
            NLSpinner().frame(maxWidth: .infinity, maxHeight: .infinity).nlPage()
        }
    }

    private var list: some View {
        let shown = folder.shown(search)
        return List {
            if folder.trouble == .offline {
                NLNotice(String(localized: "problem.offline", defaultValue: "\(pcName) is offline."), kind: .info).nlListRow()
            }
            ForEach(shown) { item in
                if item.isFolder { folderRow(item) } else { fileRow(item) }
            }
        }
        .nlList()
        .searchable(text: $search)
        .refreshable { await folder.load(model) }
        .overlay {
            if !search.isEmpty, shown.isEmpty { ContentUnavailableView.search(text: search) }
        }
    }

    private func folderRow(_ item: PCFolder.Item) -> some View {
        Button { router.open(.pcFiles(pc: pcID, path: item.path)) } label: {
            PCFileLine(item: item, name: path.isEmpty ? PCFilesWords.sharedFolder(item.name) : item.name) {
                NLIconView(.forward, .small)
            }
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("pcfiles.folder")
        .nlListRow()
    }

    private func fileRow(_ item: PCFolder.Item) -> some View {
        let transfer = fetcher.transfer(of: item, on: pcID, in: model)
        let isLarge = typeSize.isAccessibilitySize
        let isComing = transfer?.isOver == false || fetcher.asked.contains("\(pcID)/\(item.path)")
        // At the largest sizes the button goes under the name, which needs the whole width.
        let layout = isLarge ? AnyLayout(VStackLayout(alignment: .leading, spacing: NLSpace.xs)) : AnyLayout(HStackLayout(spacing: NLSpace.xs))
        return layout {
            Button { fetcher.open(item, on: pcID, model) } label: {
                PCFileLine(item: item, name: item.name, progress: transfer?.isOver == false ? transfer : nil) { EmptyView() }
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("pcfiles.file")
            if transfer?.isDone == true {
                NLIconView(.check)
                    .frame(minWidth: NLSpace.target, minHeight: NLSpace.target)
                    .accessibilityElement()
                    .accessibilityLabel(String(localized: "pcfiles.downloaded", defaultValue: "Downloaded"))
                    .accessibilityIdentifier("pcfiles.downloaded")
            } else if isLarge {
                NLButton(PCFilesWords.download, icon: .receive, kind: .secondary, size: .compact, isLoading: isComing) { keep(item) }
                    .accessibilityIdentifier("pcfiles.download")
            } else {
                NLIconButton(.receive, label: PCFilesWords.download, isLoading: isComing) { keep(item) }
                    .accessibilityIdentifier("pcfiles.download")
            }
        }
        .contextMenu {
            Button { fetcher.open(item, on: pcID, model) } label: {
                Label(String(localized: "received.open", defaultValue: "Open"), systemImage: NLIcon.open.systemName)
            }
            Button { keep(item) } label: { Label(PCFilesWords.download, systemImage: NLIcon.receive.systemName) }
        }
        .nlListRow()
    }

    private func keep(_ item: PCFolder.Item) {
        Task {
            if await fetcher.keep(item, on: pcID, model, center: center) {
                message = NLMessage(String(localized: "pcfiles.downloading", defaultValue: "It goes to Received."))
            }
        }
    }

    /// The file that's being opened, with a way to stop it.
    @ViewBuilder private var opening: some View {
        if let now = fetcher.opening, now.pc == pcID, isOnTop {
            let transfer = now.transfer.flatMap { id in model.transfers.first { $0.id == id } }
            let total = transfer.map { Int64(clamping: $0.total) } ?? now.item.size, done = transfer.map { Int64(clamping: $0.done) } ?? 0
            NLCard(padding: 0) {
                NLProgressRow(
                    now.item.name, detail: TransferWords.progress(done: done, of: total), icon: .open,
                    value: total > 0 && transfer != nil ? Double(done) / Double(total) : nil,
                    button: (.close, String(localized: "transfer.cancel", defaultValue: "Cancel"))
                ) { fetcher.cancelOpening() }
            }
            .padding(.horizontal, NLSpace.md)
            .padding(.vertical, NLSpace.xs)
            .background { theme.colors.page.ignoresSafeArea(edges: .bottom) }
            .accessibilityIdentifier("pcfiles.opening")
        }
    }
}

/// A file or folder on the PC, on one line of the list.
private struct PCFileLine<Accessory: View>: View {
    let item: PCFolder.Item
    let name: String
    var progress: Transfer?
    @ViewBuilder let accessory: Accessory
    @Environment(\.nlTheme) private var theme
    @Environment(\.nlSurface) private var surface
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let ink = theme.ink(surface)
        // The largest text needs the whole width: a name that breaks in its ending can't be read.
        let isLarge = typeSize.isAccessibilitySize
        HStack(spacing: NLSpace.sm) {
            if !isLarge { NLIconView(PCFilesWords.icon(item)).foregroundStyle(ink.secondary).frame(width: 28) }
            VStack(alignment: .leading, spacing: NLSpace.xxs) {
                NLText(name, .body, isName: true).lineLimit(isLarge ? 5 : 2).truncationMode(.middle)
                if let progress {
                    NLProgressBar(progress.fraction, state: progress.status == .paused ? .paused : .running)
                }
                if let detail { NLText(detail, .footnote).foregroundStyle(ink.secondary) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            accessory.foregroundStyle(ink.secondary)
        }
        .padding(.vertical, NLSpace.xxs)
        .frame(minHeight: NLSpace.target)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var detail: String? {
        if let progress { return TransferWords.progress(done: Int64(clamping: progress.done), of: Int64(clamping: progress.total)) }
        guard !item.isFolder else { return nil }
        return [TransferWords.bytes(item.size), item.modified?.formatted(date: .abbreviated, time: .omitted)].compactMap(\.self).joined(separator: " · ")
    }
}

enum PCFilesWords {
    static var title: String { String(localized: "pcfiles.title", defaultValue: "PC files") }
    static var download: String { String(localized: "pcfiles.download", defaultValue: "Download") }

    static func folderName(_ path: String) -> String {
        let name = path.split(separator: "/").last.map(String.init) ?? path
        return path.contains("/") ? name : sharedFolder(name)
    }

    /// The four a PC shares have names of their own in every language. The PC says them in English.
    static func sharedFolder(_ name: String) -> String {
        switch name {
        case "Downloads": String(localized: "pcfiles.downloads", defaultValue: "Downloads")
        case "Documents": String(localized: "pcfiles.documents", defaultValue: "Documents")
        case "Desktop": String(localized: "pcfiles.desktop", defaultValue: "Desktop")
        case "Pictures": String(localized: "pcfiles.pictures", defaultValue: "Pictures")
        default: name
        }
    }

    static func icon(_ item: PCFolder.Item) -> NLIcon {
        guard let type = item.type else { return .file }
        if item.isFolder { return .folder }
        if type.conforms(to: .movie) { return .video }
        if type.conforms(to: .image) { return .photo }
        if type.conforms(to: .audio) { return .music }
        if type.conforms(to: .text) { return .text }
        return .file
    }

    static func heading(_ trouble: PCFolder.Trouble, pc: String) -> String {
        switch trouble {
        case .notShared: String(localized: "pcfiles.not_shared", defaultValue: "\(pc) doesn't share its folders yet")
        case .offline: String(localized: "problem.offline", defaultValue: "\(pc) is offline.")
        case .tooOld: String(localized: "pc.too_old", defaultValue: "Update NectarLink on \(pc), then try again.")
        case .gone: String(localized: "pcfiles.gone", defaultValue: "This folder isn't on \(pc) any more.")
        case .other: String(localized: "pcfiles.failed", defaultValue: "\(pc) couldn't show this folder.")
        }
    }

    /// What to do about it. `isAway` when the PC is reached over the internet: that has a switch of its own.
    static func advice(_ trouble: PCFolder.Trouble, pc: String, isAway: Bool) -> String? {
        guard trouble == .notShared else { return nil }
        let steps = String(
            localized: "pcfiles.how_to_share",
            defaultValue: "On \(pc), open Settings, then Files, in NectarLink. Turn on “Your PC in your pocket”, and “See this PC's folders” for this iPhone.",
            comment: "Take the names of the two switches from the desktop app's own translation"
        )
        guard isAway else { return steps }
        return steps + "\n\n" + String(
            localized: "pcfiles.how_to_share_away",
            defaultValue: "You're not on the same network now. For that, turn on “Remote PC file access” there too.",
            comment: "Take the name of the switch from the desktop app's own translation"
        )
    }
}
