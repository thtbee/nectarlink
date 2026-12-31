// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Observation

/// Where the user is: the tab, what's opened on top of each, and the sheet. Every way into
/// the app (a tap, a link, a notification, a Shortcut) goes through here.
@MainActor
@Observable
final class Router {
    enum Tab: String, Hashable, Sendable, CaseIterable {
        case home, remote, settings
    }

    /// A screen that opens on top of a tab. A `String` is a PC's ID.
    enum Destination: Hashable, Sendable {
        case timeline
        case clipboard
        case chat(String)
        case pcControls(String)
        case deck(String)
        case received
        /// A folder a PC shares: the PC's ID, and where in its shared folders.
        case pcFiles(pc: String, path: String)
        case pc(String)
        case bluetooth(String)
        /// This iPhone as the PC's webcam.
        case webcam(String)
        /// The PC's sound here, and the microphone there.
        case sound(String)
        case recorder(String)
        case doorbell(String)
        case appearance
        case connection
        case files
        case shortcuts
        case help
        /// What PCs may see of this iPhone: photos, contacts.
        case onPC(PCAccess.Thing)
        /// The PCs' backups of this iPhone's photos.
        case backup
        case doctor
        case report
        case yourReports
        case about
        case licences
    }

    enum Sheet: Hashable, Identifiable, Sendable {
        /// Pairing from its start: the network question first, when it wasn't answered yet.
        case pair
        /// A pairing link opened from outside the app.
        case pairFromLink(PairingLink)
        case pcPicker
        case sendFiles
        case sendPhotos
        case scan
        /// The camera for a PC that asked for a photo or a scan.
        case capture
        /// This iPhone's screen on a PC, by the PC's ID.
        case showScreen(String)
        /// Something from the share sheet that waits because its PC is gone or none was chosen.
        case sendWaiting

        var id: Self { self }
    }

    var tab: Tab = .home
    var homePath: [Destination] = []
    var remotePath: [Destination] = []
    var settingsPath: [Destination] = []
    var sheet: Sheet?
    /// A PC's screen, over everything.
    var viewer: ScreenRequest?
    /// What a PC offered to play here.
    var watch: WatchOffer?
    /// The iPhone as a desk clock.
    var showsDesk = false

    /// Nothing lies over the tabs.
    var isClear: Bool { sheet == nil && viewer == nil && watch == nil && !showsDesk }

    /// What's opened on the tab that's showing.
    var path: [Destination] {
        switch tab {
        case .home: homePath
        case .remote: remotePath
        case .settings: settingsPath
        }
    }

    /// It's what the user looks at now: the last thing opened, with nothing over it.
    func shows(_ destination: Destination) -> Bool { isClear && path.last == destination }

    /// Opens a screen on the tab that's showing.
    func open(_ destination: Destination) {
        switch tab {
        case .home: homePath.append(destination)
        case .remote: remotePath.append(destination)
        case .settings: settingsPath.append(destination)
        }
    }

    /// Opens a screen on its own, from outside: a notification, a link, a Shortcut.
    func jump(to tab: Tab, _ destination: Destination? = nil) {
        sheet = nil
        viewer = nil
        showsDesk = false
        watch = nil
        self.tab = tab
        let path = destination.map { [$0] } ?? []
        switch tab {
        case .home: homePath = path
        case .remote: remotePath = path
        case .settings: settingsPath = path
        }
    }

    /// Leaves every screen about a PC that was just unpaired.
    func leave(pc id: String) {
        if viewer?.pc == id { viewer = nil }
        if watch?.pc == id { watch = nil }
        let isAbout: (Destination) -> Bool = { destination in
            switch destination {
            case .chat(let pc), .pcControls(let pc), .deck(let pc), .pc(let pc), .bluetooth(let pc), .doorbell(let pc), .pcFiles(let pc, _), .webcam(let pc), .sound(let pc),
                 .recorder(let pc): pc == id
            default: false
            }
        }
        for path in [\Router.homePath, \.remotePath, \.settingsPath] {
            if let first = self[keyPath: path].firstIndex(where: isAbout) {
                self[keyPath: path].removeSubrange(first...)
            }
        }
    }
}
