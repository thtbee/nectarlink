// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
        case .chat(let pc): ChatScreen(pcID: pc)
        case .pcControls(let pc): PcControlsScreen(pcID: pc)
        case .deck(let pc): DeckScreen(pcID: pc)
        case .pc(let pc): PCPage(pcID: pc)
        case .bluetooth(let pc): BluetoothScreen(pcID: pc)
        case .webcam(let pc): WebcamScreen(pcID: pc)
        case .sound(let pc): SoundScreen(pcID: pc)
        case .recorder(let pc): RecorderScreen(pcID: pc)
        case .doorbell(let pc): DoorbellScreen(pcID: pc)
        case .received: ReceivedScreen()
        case .pcFiles(let pc, let path): PCFilesScreen(pcID: pc, path: path)
        case .appearance: AppearanceScreen()
        case .connection: ConnectionScreen()
        case .files: FilesSettingsScreen()
        case .onPC(let thing): OnPCScreen(thing: thing)
        case .backup: BackupScreen()
        case .shortcuts: ShortcutsScreen()
        case .help: HelpScreen()
        case .doctor: DoctorScreen()
        case .report: ReportScreen()
        case .yourReports: YourReportsScreen()
        case .about: AboutScreen()
        case .licences: LicencesScreen()
        }
    }

    @ViewBuilder
    static func sheet(_ sheet: Router.Sheet) -> some View {
        switch sheet {
        case .pair: PairScreen()
        case .pairFromLink(let link): PairScreen(link: link)
        case .pcPicker: PCPicker()
        case .sendFiles: SendFilesSheet()
        case .sendPhotos: SendPhotosSheet()
        case .sendWaiting: SendWaitingSheet()
        case .scan: ScanSheet()
        case .capture: CaptureSheet()
        case .showScreen(let pc): ShowScreenSheet(pcID: pc)
        }
    }
}
