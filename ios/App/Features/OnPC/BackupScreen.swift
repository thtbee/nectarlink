// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkCore
import NectarlinkDesign
import NectarlinkShared
import SwiftUI
import UIKit

/// How the PCs' backups of this iPhone's photos are going, and what the iPhone can do for them.
/// What's backed up, and where to, is chosen on the PC.
struct BackupScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.nlTheme) private var theme
    @State private var isAsking = false
    @State private var mayRefresh = true

    private var access: PCAccess { model.access }
    private var backup: BackupCenter { model.backup }

    var body: some View {
        @Bindable var backup = model.backup
        NLScreen(String(localized: "backup.title", defaultValue: "Photo backup")) {
            if !access.isShared(.photos) { photosOff }
            if let text = BackupWords.end(backup.lastResult) {
                NLNotice(text, kind: .info)
                    .accessibilityIdentifier("backup.ended")
            }
            now
            ForEach(model.pcs) { section($0) }
            NLSection(
                footer: String(localized: "backup.charging_text", defaultValue: "iPhone decides when, often at night, and some days not at all. Each time you open NectarLink, your PC looks for new photos too.")
            ) {
                NLToggleRow(
                    String(localized: "backup.charging", defaultValue: "Also while charging"), icon: .charging, isOn: $backup.runsWhileCharging
                )
                .accessibilityIdentifier("backup.charging")
                if backup.runsWhileCharging {
                    if !mayRefresh {
                        NLRow(
                            String(localized: "backup.refresh_off", defaultValue: "Background App Refresh is off"),
                            subtitle: String(localized: "backup.refresh_off_text", defaultValue: "Turn it on for NectarLink in iPhone Settings."),
                            icon: .warning, accessory: .external, action: openSettings
                        )
                    }
                    NLRow(
                        String(localized: "backup.last_charge", defaultValue: "Last time while charging"),
                        value: backup.lastCharge.map(Self.moment) ?? String(localized: "backup.never", defaultValue: "Not yet")
                    )
                }
            }
            if access.permission(.photos) == .limited, access.isOn(.photos) {
                NLSection {
                    NLRow(
                        String(localized: "backup.limited", defaultValue: "Only the photos you chose"),
                        subtitle: String(localized: "on_pc.limited_hint", defaultValue: "Change the choice in iPhone Settings."),
                        icon: .photos, accessory: .external, action: openSettings
                    )
                }
            }
            NLText(
                String(localized: "backup.how", defaultValue: "Your PC copies each photo once, and again if you edit it. It never deletes any, here or there. Photos in iCloud are fetched first. With videos, the PC also keeps the moving part of Live Photos."), .footnote
            )
            .foregroundStyle(theme.colors.textSecondary)
            .padding(.horizontal, NLSpace.md)
        }
        .task(id: scenePhase) {
            if scenePhase == .active { access.refresh() }
            mayRefresh = UIApplication.shared.backgroundRefreshStatus == .available
        }
    }

    // MARK: Parts

    @ViewBuilder private var photosOff: some View {
        if access.isOn(.photos), access.permission(.photos) == .refused {
            NLNotice(
                String(localized: "on_pc.photos_refused", defaultValue: "Photos are off for NectarLink in iPhone Settings."), kind: .warning,
                button: String(localized: "action.open_settings", defaultValue: "Open Settings"), action: openSettings
            )
        } else {
            NLNotice(
                String(localized: "backup.photos_off", defaultValue: "Your PC can only back up photos it may see."), kind: .info,
                button: String(localized: "backup.share", defaultValue: "Share photos with my PC")
            ) {
                guard !isAsking else { return }
                isAsking = true
                Task {
                    await access.turnOn(.photos)
                    isAsking = false
                }
            }
            .accessibilityIdentifier("backup.share")
        }
    }

    @ViewBuilder private var now: some View {
        if let round = backup.round {
            NLSection(footer: backup.reason == .tap ? stay : nil) {
                NLProgressRow(
                    String(localized: "backup.running", defaultValue: "Backing up photos"), detail: BackupCenter.words(for: round).subtitle,
                    icon: .photos, value: round.fraction,
                    button: (icon: .close, label: String(localized: "backup.stop", defaultValue: "Stop the backup"))
                ) { backup.stop() }
                    .accessibilityIdentifier("backup.round")
            }
        } else {
            NLButton(String(localized: "backup.now", defaultValue: "Back up now"), icon: .save, fills: true) { backup.backUpNow() }
                .disabled(backup.candidates.isEmpty || !access.isShared(.photos))
                .accessibilityIdentifier("backup.now")
        }
    }

    private var stay: String {
        backup.isContinuing
            ? String(localized: "backup.may_leave", defaultValue: "You can leave NectarLink. iPhone shows how far it is.")
            : String(localized: "backup.stay", defaultValue: "Keep NectarLink open until it's done. iPhone gives it no time in the background now.")
    }

    @ViewBuilder private func section(_ pc: PC) -> some View {
        let status = backup.statuses[pc.id]
        NLSection {
            NLRow(
                pc.name, subtitle: BackupWords.state(status, isConnected: pc.isConnected, knows: pc.offers(CapabilityID.photosBackup)),
                icon: pc.kind == .laptop ? .laptop : .pc
            )
            .accessibilityIdentifier("backup.pc.\(pc.id)")
            if let status, status.step != .off {
                NLRow(
                    String(localized: "backup.finished", defaultValue: "Last finished"),
                    value: status.finished.map(Self.moment) ?? String(localized: "backup.never", defaultValue: "Not yet")
                )
                NLRow(String(localized: "backup.copied", defaultValue: "Backed up"), value: status.copied.formatted())
                NLRow(
                    String(localized: "backup.videos", defaultValue: "Videos too"),
                    value: status.videos ? String(localized: "settings.on", defaultValue: "On") : String(localized: "settings.off", defaultValue: "Off")
                )
                if status.held > 0 {
                    NLRow(
                        String(localized: "backup.held", defaultValue: "Couldn't be copied yet"),
                        subtitle: String(localized: "backup.held_text", defaultValue: "Your PC tries them again later."), value: status.held.formatted()
                    )
                }
            }
        }
    }

    private static func moment(_ date: Date) -> String {
        date.formatted(.relative(presentation: .named))
    }

    private func openSettings() {
        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
    }
}
