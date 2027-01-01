// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Lock, unlock and wake: from your phone, with your fingerprint.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property Component lockExtra

    settingsSection: "lock_wake"
    iconPath: page.category("lock_wake").icon
    title: page.sectionTitle("lock_wake")
    subtitle: page.category("lock_wake").subtitle
    groupLabel: page.groupLabelFor("lock_wake")
    onePage: page.onePage
    shown: page.sectionShown("lock_wake")
    isNew: page.newSections.indexOf("lock_wake") >= 0
    chipKind: page.statusOf("lock_wake").kind
    chipText: page.statusOf("lock_wake").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("lock_wake")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            kinds: ["phone", "tablet"]
            rows: page.featureRows.lock_wake
            extra: lockExtra
            onOpenPermissions: page.showSection("permissions")
        }

        // Phones aren't offered to wake a Mac.
        Card {
            readonly property bool platformExcluded: page.onMac
            visible: !platformExcluded
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.power
                    title: qsTranslate("SettingsPage", "Wake from your phone")
                    description: {
                        const adapter = Diagnostics.wakeAdapter
                        const state = Diagnostics.wakeState
                        if (state === "none" || adapter.length === 0)
                            return qsTranslate("SettingsPage", "No active network adapter found.")
                        if (state === "enabled")
                            return qsTranslate("SettingsPage", "%1 · Wake on Magic Packet ready.").arg(adapter)
                        // Device Manager is Windows' own.
                        return Qt.platform.os === "windows"
                            ? qsTranslate("SettingsPage", "%1 · Turn on Wake on Magic Packet in Device Manager.").arg(adapter)
                            : qsTranslate("SettingsPage", "%1 · Turn on Wake-on-LAN in the adapter's settings.").arg(adapter)
                    }
                    Row {
                        spacing: 6
                        StatusDot {
                            anchors.verticalCenter: parent.verticalCenter
                            online: Diagnostics.wakeState === "enabled"
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            muted: true
                            text: Diagnostics.wakeState === "enabled" ? qsTranslate("SettingsPage", "Ready")
                                : Diagnostics.wakeState === "disabled"
                                  ? (Qt.platform.os === "windows" ? qsTranslate("SettingsPage", "Off in Windows") : qsTranslate("SettingsPage", "Off in the adapter's settings"))
                                : Diagnostics.wakeState === "unknown" ? qsTranslate("SettingsPage", "Check settings")
                                : qsTranslate("SettingsPage", "No adapter")
                        }
                    }
                }
            }
        }
    }
}
