// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI

/// Which view shows for each place in `Router`. Each feature puts its own screen in here.
@MainActor
enum ScreenMap {
    @ViewBuilder
    static func root(_ tab: Router.Tab) -> some View {
        switch tab {
        case .home: Text(verbatim: "Home")
        case .remote: Text(verbatim: "Remote")
        case .settings: Text(verbatim: "Settings")
        }
    }

    @ViewBuilder
    static func screen(_ destination: Router.Destination) -> some View {
        switch destination {
        case .received: ReceivedScreen()
        default: Text(verbatim: String(describing: destination))
        }
    }

    @ViewBuilder
    static func sheet(_ sheet: Router.Sheet) -> some View {
        switch sheet {
        case .pair: PairScreen()
        case .pairFromLink(let link): PairScreen(link: link)
        case .sendFiles: SendFilesSheet()
        case .sendPhotos: SendPhotosSheet()
        case .sendWaiting: SendWaitingSheet()
        case .scan: ScanSheet()
        default: Text(verbatim: String(describing: sheet))
        }
    }
}
