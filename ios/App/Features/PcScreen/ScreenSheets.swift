// SPDX-License-Identifier: GPL-3.0-or-later

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

enum ScreenWords {
    static var title: String { String(localized: "screen.title", defaultValue: "PC screen") }
    static var choose: String { String(localized: "screen.choose", defaultValue: "Choose what to see") }
    static var camera: String { String(localized: "screen.camera", defaultValue: "The PC's webcam") }
    static var quality: String { String(localized: "screen.quality", defaultValue: "Picture quality") }
    static func screen(_ number: Int) -> String { String(localized: "screen.number", defaultValue: "Screen \(number)") }
}

/// The PC's screens, its open windows and its webcam, to pick what shows.
struct ScreenSourceSheet: View {
    let pc: PC
    let screen: PcScreenModel

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var windows: [PcWindow]?

    var body: some View {
        NLSheet(ScreenWords.choose, height: .half) {
            NLSection(String(localized: "screen.screens", defaultValue: "Screens")) {
                if screen.displays.isEmpty {
                    row(pc.name, nil, isChosen: screen.source == .screen) { screen.show(.screen) }
                } else {
                    ForEach(Array(screen.displays.enumerated()), id: \.element.id) { index, display in
                        row(
                            ScreenWords.screen(index + 1),
                            "\(display.width) × \(display.height)" + (display.primary && screen.displays.count > 1 ? " · " + String(localized: "screen.main", defaultValue: "main screen") : ""),
                            display.preview, isChosen: screen.source == .screen && index == screen.index
                        ) { screen.show(display: display.id) }
                        .accessibilityIdentifier("screen.display.\(index + 1)")
                    }
                }
            }
            if pc.canUse("mirror.windows") {
                NLSection(
                    String(localized: "screen.windows", defaultValue: "Windows"),
                    footer: String(localized: "screen.windows_why", defaultValue: "A window on its own is only to look at.")
                ) {
                    if let windows {
                        if windows.isEmpty { NLRow(String(localized: "screen.no_windows", defaultValue: "No window is open.")) }
                        ForEach(windows, id: \.id) { window in
                            row(window.title, nil, window.preview, isChosen: screen.source == .window(id: window.id, title: window.title)) {
                                screen.show(.window(id: window.id, title: window.title))
                            }
                        }
                    } else {
                        NLRow(String(localized: "screen.reading_windows", defaultValue: "Looking for windows"), isLoading: true)
                    }
                }
            }
            if pc.canUse("mirror.camera") {
                NLSection {
                    NLRow(ScreenWords.camera, icon: .webcam, accessory: .selected(screen.source == .camera)) {
                        screen.show(.camera)
                        dismiss()
                    }
                    .accessibilityIdentifier("screen.camera")
                }
            }
        }
        .task {
            await screen.readPreviews()
            guard pc.canUse("mirror.windows") else { return }
            let id = pc.id
            windows = (try? await model.attempt { try await $0.pcWindows(pcId: id) }) ?? []
        }
    }

    private func row(_ title: String, _ detail: String?, _ preview: Data = Data(), isChosen: Bool, _ pick: @escaping () -> Void) -> some View {
        Button {
            pick()
            dismiss()
        } label: {
            HStack(spacing: NLSpace.sm) {
                if let picture = UIImage(data: preview) {
                    Image(uiImage: picture).resizable().scaledToFit().frame(width: 72, height: 45).clipShape(.rect(cornerRadius: 6)).padding(.vertical, NLSpace.xs).accessibilityHidden(true)
                }
                NLRow(title, subtitle: detail, accessory: .selected(isChosen)).padding(.horizontal, -NLSpace.md)
            }
            .padding(.horizontal, NLSpace.md)
            .contentShape(.rect)
        }
        .buttonStyle(NLRowStyle())
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

struct ScreenQualitySheet: View {
    let quality: ScreenQuality
    let isOverInternet: Bool
    let pick: (ScreenQuality) -> Void

    var body: some View {
        NLSheet(ScreenWords.quality) {
            NLSection(
                String(localized: "screen.sharpness", defaultValue: "Sharpness"),
                footer: isOverInternet ? String(localized: "screen.internet_note", defaultValue: "You're connected over the internet, so it's 720p and 30 pictures a second at most.") : nil
            ) {
                ForEach(ScreenQuality.heights, id: \.self) { height in
                    NLRow("\(height)p", accessory: .selected(quality.height == height)) { pick(ScreenQuality(height: height, rate: quality.rate)) }
                        .accessibilityIdentifier("screen.height.\(height)")
                }
            }
            NLSection(String(localized: "screen.smoothness", defaultValue: "Pictures a second")) {
                ForEach(ScreenQuality.rates(display: Self.display), id: \.self) { rate in
                    NLRow("\(rate)", accessory: .selected(quality.rate == rate)) { pick(ScreenQuality(height: quality.height, rate: rate)) }
                }
            }
        }
    }

    private static var display: Int {
        UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.screen.maximumFramesPerSecond }.max() ?? 60
    }
}
