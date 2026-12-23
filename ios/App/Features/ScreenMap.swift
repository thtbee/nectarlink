// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI

/// Which view shows for each place in `Router`. Each feature puts its own screen in here.
@MainActor
enum ScreenMap {
    @ViewBuilder
    static func root(_ tab: Router.Tab) -> some View {
        switch tab {
        case .home: HomeScreen()
        case .remote: RemoteScreen()
        case .settings: SettingsScreen()
        }
    }

    @ViewBuilder
    static func screen(_ destination: Router.Destination) -> some View {
        switch destination {
        case .timeline: TimelineScreen()
        case .clipboard: ClipboardScreen()
        case let .chat(pc): ChatScreen(pcID: pc)
        case let .pcControls(pc): PcControlsScreen(pcID: pc)
        case let .deck(pc): DeckScreen(pcID: pc)
        case let .pc(pc): PCPage(pcID: pc)
        case .appearance: AppearanceScreen()
        case .connection: ConnectionScreen()
        case .files: FilesSettingsScreen()
        case .shortcuts: ShortcutsScreen()
        case .help: HelpScreen()
        case .doctor: DoctorScreen()
        case .report: ReportScreen()
        case .yourReports: YourReportsScreen()
        case .about: AboutScreen()
        case .licences: LicencesScreen()
        case let .onPC(thing): OnPCScreen(thing: thing)
        case .received: ReceivedScreen()
        }
    }

    @ViewBuilder
    static func sheet(_ sheet: Router.Sheet) -> some View {
        switch sheet {
        case .pair: PairScreen()
        case let .pairFromLink(link): PairScreen(link: link)
        case .pcPicker: PCPicker()
        case .sendFiles: SendFilesSheet()
        case .sendPhotos: SendPhotosSheet()
        case .scan: ScanSheet()
        case .sendWaiting: SendWaitingSheet()
        }
    }
}
