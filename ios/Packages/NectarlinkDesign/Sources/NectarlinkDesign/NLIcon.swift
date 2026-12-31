// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import SwiftUI

/// The app's symbols (SF Symbols), one per thing, so the same thing looks the same on every
/// screen. Add one here rather than naming a symbol in a screen.
public enum NLIcon: String, CaseIterable, Sendable {
    // Tabs
    case home = "house"
    case remote = "computermouse"
    case settings = "gearshape"

    // Things
    case pc = "desktopcomputer"
    case laptop = "laptopcomputer"
    case phone = "iphone"
    case file = "doc"
    case files = "doc.on.doc"
    case folder = "folder"
    case photo = "photo"
    case photos = "photo.on.rectangle"
    case video = "video"
    case music = "music.note"
    case link = "link"
    case text = "text.alignleft"
    case note = "note.text"
    case clipboard = "list.clipboard"
    case battery = "battery.75percent"
    case charging = "bolt.fill"

    // Features
    case deck = "square.grid.2x2"
    case scan = "document.viewfinder"
    case qrCode = "qrcode.viewfinder"
    case chat = "bubble.left.and.text.bubble.right"
    case timeline = "clock.arrow.circlepath"
    case touchpad = "rectangle.and.hand.point.up.left"
    case keyboard = "keyboard"
    case slides = "rectangle.on.rectangle"
    case laser = "scope"
    case doctor = "stethoscope"
    case report = "exclamationmark.bubble"
    case shortcuts = "square.2.layers.3d"
    case appearance = "paintpalette"
    case language = "globe"
    case about = "info.circle"
    case help = "questionmark.circle"
    case permissions = "hand.raised"
    case contacts = "person.crop.circle"
    case notifications = "bell"
    case privacy = "lock.shield"
    case code = "chevron.left.forwardslash.chevron.right"
    case licences = "doc.plaintext"

    // Actions
    case send = "paperplane"
    case receive = "tray.and.arrow.down"
    case share = "square.and.arrow.up"
    case save = "square.and.arrow.down"
    case copy = "square.on.square"
    case paste = "doc.on.clipboard"
    case open = "arrow.up.forward.app"
    case search = "magnifyingglass"
    case filter = "line.3.horizontal.decrease"
    case add = "plus"
    case remove = "minus.circle"
    case delete = "trash"
    case edit = "pencil"
    case pin = "pin"
    case unpin = "pin.slash"
    case retry = "arrow.clockwise"
    case more = "ellipsis"
    case close = "xmark"
    case check = "checkmark"
    case pair = "plus.viewfinder"
    case unpair = "personalhotspot.slash"
    case reveal = "eye"
    case conceal = "eye.slash"

    // The PC
    case lock = "lock"
    case unlock = "lock.open"
    case wake = "power"
    case sleep = "moon"
    case hibernate = "moon.zzz"
    case screenOff = "display"
    case restart = "arrow.trianglehead.clockwise"
    case ring = "bell.and.waves.left.and.right"
    case wifi = "wifi"
    case wifiOff = "wifi.slash"
    case bluetooth = "antenna.radiowaves.left.and.right"
    case mobileData = "cellularbars"
    case volume = "speaker.wave.2"
    case muted = "speaker.slash"
    case output = "hifispeaker"
    case play = "play.fill"
    case pause = "pause.fill"
    case next = "forward.end.fill"
    case previous = "backward.end.fill"

    // Remote and Deck
    case arrowLeft = "arrow.left"
    case arrowRight = "arrow.right"
    case arrowUp = "arrow.up"
    case arrowDown = "arrow.down"
    case timer = "timer"
    case recording = "waveform"
    case gamepad = "gamecontroller"
    case mic = "mic"
    case micOff = "mic.slash"
    case volumeUp = "speaker.plus"
    case volumeDown = "speaker.minus"
    case desktop = "menubar.dock.rectangle"
    case windows = "macwindow.on.rectangle"
    case screenshot = "camera.viewfinder"
    case command = "command"
    case app = "app.dashed"
    case terminal = "terminal"
    case sparkle = "sparkles"
    case star = "star"
    case bolt = "bolt"
    case toggle = "switch.2"
    case zoomIn = "plus.magnifyingglass"
    case zoomOut = "minus.magnifyingglass"
    case zoomOff = "1.magnifyingglass"
    case hideKeyboard = "keyboard.chevron.compact.down"
    case click = "cursorarrow.click"
    case rightClick = "contextualmenu.and.cursorarrow"
    case pcScreen = "play.display"
    case pointer = "cursorarrow"
    case touch = "hand.tap"
    case taskView = "rectangle.3.group"
    case turn = "rotate.right"
    case tune = "slider.horizontal.3"
    case webcam = "web.camera"
    case flashlight = "flashlight.on.fill"
    case undo = "arrow.uturn.backward"
    case escape = "escape"
    case tasks = "checklist"
    case deskClock = "deskclock"
    case smallWindow = "pip.enter"
    case back10 = "gobackward.10"
    case forward10 = "goforward.10"

    // States
    case warning = "exclamationmark.triangle"
    case error = "exclamationmark.circle"
    case waiting = "clock"
    case locked = "lock.fill"
    case forward = "chevron.forward"
    case choose = "chevron.up.chevron.down"

    /// The symbol's name, for Apple's own views (`Label`, `Tab`, a Control).
    public var systemName: String { rawValue }
    public var image: Image { Image(systemName: rawValue) }
}

/// An icon at one of the design's sizes, growing with the text. Decoration for VoiceOver: what
/// it stands for is in the words next to it, or in the label of its button.
public struct NLIconView: View {
    public enum Size: Sendable {
        /// Beside small words.
        case small
        /// In a row or a button.
        case medium
        /// On a tile.
        case large
        /// By itself, on an empty screen.
        case huge
    }

    private let icon: NLIcon
    private let size: Size
    @ScaledMetric(relativeTo: .body) private var scale: CGFloat = 1

    public init(_ icon: NLIcon, _ size: Size = .medium) {
        self.icon = icon
        self.size = size
    }

    private var points: CGFloat {
        switch size {
        case .small: Tokens.iconSmall
        case .medium: Tokens.iconMedium
        case .large: Tokens.iconLarge
        case .huge: Tokens.iconHuge
        }
    }

    public var body: some View {
        icon.image
            .symbolRenderingMode(.monochrome)
            // The glyph fills about 85 % of a font's size, and the design's sizes are the glyph's.
            .font(.system(size: points * 0.88 * min(scale, 2), weight: .medium))
            .frame(minWidth: points * min(scale, 2), minHeight: points * min(scale, 2))
            .accessibilityHidden(true)
    }
}
