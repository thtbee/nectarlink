// SPDX-License-Identifier: GPL-3.0-or-later
import NectarlinkDesign
import SwiftUI

/// The words on the pages. In Arabic for right to left, in Russian and Vietnamese for letters
/// Graphite's faces lack.
struct Sample {
    let home, pc, detail, send, files, photos, remote, deck, scan, lock, chat, playing, waiting: String

    static let current: Sample = switch Locale.current.language.languageCode?.identifier {
    case "ar":
        Sample(
            home: "الرئيسية", pc: "Studio PC", detail: "Wi-Fi", send: "إرسال الحافظة", files: "إرسال ملفات",
            photos: "إرسال صور", remote: "التحكم عن بُعد", deck: "Deck", scan: "مسح ضوئي", lock: "قفل",
            chat: "محادثة", playing: "قيد التشغيل", waiting: "جارٍ الإرسال"
        )
    case "ru":
        Sample(
            home: "Главная", pc: "Studio PC", detail: "Wi-Fi", send: "Отправить буфер обмена", files: "Отправить файлы",
            photos: "Отправить фото", remote: "Управление", deck: "Deck", scan: "Сканировать", lock: "Заблокировать",
            chat: "Чат", playing: "Сейчас играет", waiting: "Отправляется"
        )
    default:
        Sample(
            home: "Home", pc: "Studio PC", detail: "Wi-Fi", send: "Send clipboard", files: "Send files",
            photos: "Send photos", remote: "Remote", deck: "Deck", scan: "Scan", lock: "Lock", chat: "Chat",
            playing: "Now playing", waiting: "On the way"
        )
    }
}

/// The components together, the way Home uses them, in Apple's tab bar.
struct HomePage: View {
    private let words = Sample.current
    @State private var volume = 0.62

    var body: some View {
        TabView {
            Tab(words.home, systemImage: NLIcon.home.systemName) {
                NavigationStack {
                    NLScreen(words.home, large: true) {
                        NLCard(.hero) {
                            HStack(alignment: .firstTextBaseline) {
                                NLStateLine(.connected, detail: words.detail)
                                Spacer()
                                NLBattery(level: 82, charging: true)
                            }
                            NLText(words.pc, .display, isName: true)
                            NLButton(words.send, icon: .clipboard, fills: true) {}
                            HStack(spacing: NLSpace.gutter) {
                                NLButton(words.files, icon: .files, kind: .secondary, fills: true) {}
                                NLButton(words.photos, icon: .photos, kind: .secondary, fills: true) {}
                            }
                        }
                        NLTileGrid {
                            NLTile(words.remote, icon: .remote) {}
                            NLTile(words.deck, icon: .deck) {}
                            NLTile(words.scan, icon: .scan) {}
                            NLTile(words.lock, icon: .lock, state: .loading) {}
                            NLTile(words.chat, icon: .chat, state: .unavailable) {}
                        }
                        NLSection(words.playing) {
                            NLSliderRow("Speakers (Realtek)", icon: .volume, value: $volume)
                        }
                        NLSection(words.waiting) {
                            NLProgressRow(
                                "Holiday in Norway.mov", detail: "210 MB / 512 MB", icon: .video, value: 0.41,
                                button: (.close, "Cancel")
                            )
                        }
                        EndMark()
                    }
                    .toolbar {
                        ToolbarItem(placement: .primaryAction) {
                            Button("Pair a PC", systemImage: NLIcon.pair.systemName) {}
                        }
                    }
                }
            }
            Tab(words.remote, systemImage: NLIcon.remote.systemName) { Color.clear }
            Tab("Settings", systemImage: NLIcon.settings.systemName) { Color.clear }
        }
    }
}

/// The last thing on a page: the test scrolls until it sees it.
struct EndMark: View {
    var body: some View {
        Color.clear.frame(height: 1)
            .accessibilityElement()
            .accessibilityLabel("End")
            .accessibilityIdentifier("end")
    }
}

struct ButtonsPage: View {
    var body: some View {
        NLScreen("Buttons") {
            ForEach([NLCardKind.plain, .hero], id: \.self) { kind in
                NLCard(kind) {
                    VStack(alignment: .leading, spacing: NLSpace.sm) {
                        ForEach(NLButtonKind.allCases, id: \.self) { kind in
                            HStack(spacing: NLSpace.xs) {
                                NLButton("Send", icon: .send, kind: kind) {}
                                NLButton("Send", kind: kind) {}.disabled(true)
                            }
                        }
                        NLButton("Sending", kind: .primary, isLoading: true, fills: true) {}
                        HStack(spacing: NLSpace.xs) {
                            NLButton("Try again", kind: .secondary, size: .compact) {}
                            NLButton("Reconnect", icon: .retry, kind: .outline, size: .compact) {}
                        }
                        HStack(spacing: NLSpace.xs) {
                            NLIconButton(.play, label: "Play", kind: .primary) {}
                            NLIconButton(.next, label: "Next", kind: .secondary) {}
                            NLIconButton(.pin, label: "Pin", kind: .outline) {}
                            NLIconButton(.more, label: "More") {}
                            NLIconButton(.delete, label: "Delete", kind: .danger) {}
                            NLIconButton(.next, label: "Next", kind: .secondary) {}.disabled(true)
                        }
                    }
                }
            }
            PasteButton(payloadType: String.self) { _ in }.nlPasteButton()
            EndMark()
        }
    }
}

struct TilesPage: View {
    var body: some View {
        NLScreen("Tiles") {
            grid
            NLCard { grid }
            NLCard(.hero) { grid }
            EndMark()
        }
    }

    private var grid: some View {
        NLTileGrid {
            NLTile("Remote", icon: .remote) {}
            NLTile("Wi-Fi", subtitle: "Home", icon: .wifi, state: .on) {}
            NLTile("Lock", icon: .lock, state: .loading) {}
            NLTile("Chat", icon: .chat, state: .unavailable) {}
            NLTile("Build", icon: .code, state: .locked) {}
            NLTile("Sleep", subtitle: "Didn't work", icon: .sleep, state: .failed) {}
        }
    }
}

struct RowsPage: View {
    @State private var on = true
    @State private var off = false
    @State private var volume = 0.4

    var body: some View {
        NLScreen("Rows") {
            NLSection("Connection", footer: "NectarLink connects straight to your PC. Nothing goes through a server of ours.") {
                NLRow("Studio PC", subtitle: "Windows 11", icon: .pc, value: "Connected", accessory: .forward) {}
                NLToggleRow("Use mobile data", subtitle: "Files may cost you.", icon: .mobileData, isOn: $on)
                NLToggleRow("Find my phone", icon: .ring, isOn: $off)
                NLToggleRow("Clipboard history", isOn: $on, isLoading: true)
            }
            NLSection("Sound") {
                NLSliderRow("Speakers", icon: .volume, value: $volume)
                NLRow("Output", icon: .output, value: "Speakers (Realtek Audio)", accessory: .choose) {}
                NLRow("Camera", subtitle: "Off in iPhone Settings", icon: .scan, accessory: .external) {}
            }
            NLSection("PCs") {
                NLRow("Studio PC", accessory: .selected(true)) {}
                NLRow("Laptop", accessory: .selected(false)) {}
                NLRow("Wake", icon: .wake, isLoading: true) {}
                NLRow("Sleep", icon: .sleep, error: "Studio PC didn't answer.") {}
                NLRow("Hibernate", subtitle: "Not on this PC", icon: .hibernate) {}.disabled(true)
                NLRow("Unpair", icon: .unpair, isDanger: true) {}
            }
            EndMark()
        }
    }
}

struct StatesPage: View {
    var body: some View {
        NLScreen("States") {
            ForEach([NLCardKind.plain, .hero], id: \.self) { kind in
                NLCard(kind) {
                    VStack(alignment: .leading, spacing: NLSpace.sm) {
                        NLStateLine(.connected, detail: "Wi-Fi · 4 ms")
                        NLStateLine(.connecting)
                        NLStateLine(.offline, detail: "2 h")
                        HStack(spacing: NLSpace.md) {
                            NLBattery(level: 82, charging: true)
                            NLBattery(level: 45, charging: false)
                            NLBattery(level: 9, charging: false)
                        }
                        HStack(spacing: NLSpace.xs) {
                            NLBadge("New", kind: .accent)
                            NLBadge("Windows")
                            NLBadge("Update", kind: .warning)
                            NLBadge("Off", kind: .danger)
                        }
                        NLProgressBar(0.4)
                        NLProgressBar(0.7, state: .paused)
                        NLProgressBar(0.2, state: .failed)
                        NLSpinner()
                    }
                }
            }
            NLSection("Transfers") {
                NLProgressRow("IMG_4821.HEIC", detail: "3 of 12", icon: .photos, value: 0.25, button: (.pause, "Pause"))
                NLProgressRow("Backup.zip", detail: "Paused by iPhone. Open NectarLink to go on.", icon: .file, value: 0.6, state: .paused, button: (.play, "Resume"))
                NLProgressRow("A very long file name that goes on for two lines and then some.pdf", detail: "Not enough space on this iPhone.", icon: .file, value: 0.1, state: .failed, button: (.retry, "Try again"))
            }
            EndMark()
        }
    }
}

struct MessagesPage: View {
    @State private var message: NLMessage?

    var body: some View {
        NLScreen("Messages") {
            NLNotice("Your PC is on another network. Put both on the same Wi-Fi.")
            NLNotice("NectarLink can't see your network. In Settings, turn on Local Network for NectarLink.", kind: .warning, button: "Open Settings") {}
            NLNotice("Your PC is here but doesn't let the iPhone in. Allow NectarLink in its firewall.", kind: .error, button: "Try again", secondButton: "Fix connection") {} second: {}
            NLCard { NLErrorLine("Studio PC didn't answer.") }
            EndMark()
        }
        .nlToast($message)
        .onAppear { message = NLMessage("Sent to Studio PC") }
    }
}

struct FormsPage: View {
    @Binding var appearance: NLAppearance
    @State private var name = "Bee's iPhone"
    @State private var empty = ""

    var body: some View {
        NLScreen("Forms") {
            NLAppearancePicker($appearance)
            NLField("Name", text: $name)
            NLField("Name", text: $empty, prompt: "iPhone", error: "Give it a name.")
            NLCard { NLField("What happened?", text: $empty, prompt: "In your own words", lines: 3...6) }
            NLField("Name", text: $name).disabled(true)
            Picker("Remote", selection: $empty) {
                Text(verbatim: "Touchpad").tag("")
                Text(verbatim: "Keyboard").tag("k")
                Text(verbatim: "Slides").tag("s")
            }
            .pickerStyle(.segmented)
            NLCodeDigits("482913")
            NLScanFrame().frame(width: 180).padding().background(.black)
            NLMark(size: 72)
            EndMark()
        }
    }
}

struct TypePage: View {
    private let titles = ["Studio PC", "Trò chuyện", "Zażółć gęślą jaźń", "Главная страница", "你好，世界", "الرئيسية", "İstanbul ışığı"]

    var body: some View {
        NLScreen("Type") {
            NLCard {
                NLText("Display", .display)
                NLText("Title", .title)
                NLText("Headline", .headline)
                NLText("Body: your iPhone and your PC, linked directly.", .body)
                NLText("Callout", .callout)
                NLText("Now playing", .label)
                NLText("A label that is a whole sentence", .label)
                NLText("Bee's PC", .label, isName: true)
                NLText("Footnote", .footnote)
                NLText("Caption", .caption)
                NLText("482 913", .code)
            }
            NLCard {
                ForEach(titles, id: \.self) { title in
                    NLText(title, .title)
                    NLText(title, .label)
                }
            }
            EndMark()
        }
    }
}

struct ColorsPage: View {
    var body: some View {
        NLScreen("Colors") {
            ForEach(NLSeed.allCases) { seed in
                NLText(seed.rawValue, .label)
                HStack(spacing: NLSpace.xs) {
                    Swatches(theme: NLTheme(dark: false, seed: seed))
                    Swatches(theme: NLTheme(dark: true, seed: seed))
                }
            }
            NLText("graphite", .label)
            HStack(spacing: NLSpace.xs) {
                Swatches(theme: NLTheme(look: .graphite))
                Swatches(theme: NLTheme(look: .graphite, dark: true))
            }
            EndMark()
        }
    }

    private struct Swatches: View {
        let theme: NLTheme

        var body: some View {
            VStack(spacing: NLSpace.xs) {
                NLCard(.hero, padding: NLSpace.sm) { NLStateLine(.connected) }
                NLCard(padding: NLSpace.sm) {
                    NLText("Card", .headline)
                    NLButton("Send", size: .compact) {}
                    NLButton("Later", kind: .secondary, size: .compact) {}
                }
            }
            .padding(NLSpace.xs)
            .background(theme.colors.page)
            .environment(\.nlTheme, theme)
        }
    }
}

struct SheetPage: View {
    let tall: Bool
    @State private var shown = true

    var body: some View {
        NLScreen("Sheets") {
            NLButton("Open") { shown = true }
            ForEach(0..<8, id: \.self) { number in
                NLCard { NLText("Card \(number)", .headline) }
            }
        }
        .sheet(isPresented: $shown) {
            NLSheet("Send to Studio PC", height: tall ? .full : .fitted) {
                NLSection {
                    NLRow("IMG_4821.HEIC", subtitle: "3.1 MB", icon: .photo)
                    NLRow("Contract.pdf", subtitle: "820 KB", icon: .file)
                }
                NLText("Sending 1 of 2. You can leave the app.", .callout)
                EndMark()
            } actions: {
                NLButton("Send", icon: .send, fills: true) {}
                NLButton("Cancel", kind: .plain, fills: true) {}
            }
        }
    }
}

struct EmptyPage: View {
    var body: some View {
        NLScreen("Timeline") {
            NLEmpty("Pair your PC to start", message: "Your iPhone and your PC, linked directly. No account, no cloud.", icon: .pc) {
                NLButton("Pair a PC", icon: .pair, fills: true) {}
                NLButton("Get NectarLink for your PC", kind: .secondary, fills: true) {}
                NLButton("What it can do", kind: .plain) {}
            }
            NLCard { NLEmpty("Nothing here yet", message: "What you send and receive shows here.", icon: .timeline) }
            EndMark()
        }
    }
}
