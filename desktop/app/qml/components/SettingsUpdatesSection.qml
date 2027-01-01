// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Updates: checks, channel and what's new.
SettingsSection {
    required property Item page

    settingsSection: "updates"
    iconPath: page.category("updates").icon
    title: page.sectionTitle("updates")
    subtitle: page.category("updates").subtitle
    groupLabel: page.groupLabelFor("updates")
    onePage: page.onePage
    shown: page.sectionShown("updates")
    isNew: page.newSections.indexOf("updates") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("updates")

    // `{ version, at, why, byHand }`, null before the first update.
    readonly property var lastUpdate: Updater.lastUpdate.length > 0 ? JSON.parse(Updater.lastUpdate) : null

    Card {
        width: parent.width
        Column {
            width: parent.width
            Glides {}
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.download
                title: qsTranslate("SettingsPage", "NectarLink %1").arg(AppController.version)
                description: Updater.updateStatus.length > 0
                             ? Updater.updateStatus
                             : !Updater.canUpdate
                             // No Mac app updates itself, however it was installed.
                             ? page.onMac ? "" : qsTranslate("SettingsPage", "This copy doesn't update itself. The installer version does.")
                             : Updater.updateCheckedAt > 0
                             ? qsTranslate("SettingsPage", "Last checked %1").arg(new Date(Updater.updateCheckedAt * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat))
                             : qsTranslate("SettingsPage", "Not checked yet.")
                Row {
                    spacing: 8
                    // The download's progress, or a spinner while its size isn't known.
                    ProgressBar {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: Updater.updateBusy && Updater.updateProgress >= 0
                        value: Updater.updateProgress
                        label: qsTranslate("SettingsPage", "Update download")
                    }
                    Spinner {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: Updater.updateBusy && Updater.updateProgress < 0
                    }
                    Button {
                        visible: Updater.canUpdate
                        anchors.verticalCenter: parent.verticalCenter
                        size: "sm"
                        variant: Updater.updateVersion.length > 0 ? "fill" : "tonal"
                        iconPath: Icons.refresh
                        enabled: !Updater.updateBusy
                        text: Updater.updateVersion.length > 0
                              ? qsTranslate("SettingsPage", "Update to %1").arg(Updater.updateVersion)
                              : qsTranslate("SettingsPage", "Check for updates")
                        onClicked: Updater.updateVersion.length > 0
                                   ? Updater.installUpdate() : Updater.checkForUpdates()
                    }
                }
            }
            Divider { width: parent.width; visible: onlyMeRow.visible }
            // Installed without an administrator (#901): some of it needs one after all.
            ListRow {
                id: onlyMeRow
                objectName: "onlyMeRow"
                width: parent.width
                visible: Updater.onlyMe
                iconPath: StrokeIcons.settingsLock
                title: qsTranslate("SettingsPage", "Installed only for you")
                description: qsTranslate("SettingsPage", "Unlock with phone, and the phone as a webcam in other apps, need NectarLink installed for everyone.")
                Button {
                    objectName: "forEveryoneButton"
                    text: qsTranslate("SettingsPage", "Install for everyone…")
                    variant: "tonal"
                    size: "sm"
                    enabled: !Updater.updateBusy
                    onClicked: Updater.installForEveryone()
                }
            }
            Divider { width: parent.width; visible: lastUpdateRow.visible }
            ListRow {
                id: lastUpdateRow
                width: parent.width
                visible: Updater.canUpdate && Boolean(lastUpdate)
                iconPath: StrokeIcons.history
                title: qsTranslate("SettingsPage", "Last update")
                description: {
                    if (!lastUpdate)
                        return ""
                    const when = new Date(lastUpdate.at * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat)
                    return [lastUpdate.version, when, lastUpdate.why].filter((part) => part.length > 0).join(" · ")
                }
                Button {
                    objectName: "downloadPageButton"
                    visible: Boolean(lastUpdate) && lastUpdate.byHand === true
                    text: qsTranslate("SettingsPage", "Download page")
                    variant: "tonal"
                    size: "sm"
                    onClicked: Links.open("releases")
                }
            }
            Divider { width: parent.width; visible: goBackRow.visible }
            ListRow {
                id: goBackRow
                width: parent.width
                visible: Updater.goBackTo.length > 0
                iconPath: StrokeIcons.history
                title: qsTranslate("SettingsPage", "Go back to %1").arg(Updater.goBackTo)
                description: qsTranslate("SettingsPage", "If this version causes trouble. Until %1.")
                    .arg(new Date(Updater.goBackUntil * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat))
                Button {
                    objectName: "goBackButton"
                    text: qsTranslate("SettingsPage", "Go back")
                    variant: "tonal"
                    size: "sm"
                    enabled: !Updater.updateBusy
                    onClicked: Updater.askAboutGoingBack()
                }
            }
            Divider { width: parent.width }
            ListRow {
                width: parent.width
                iconPath: StrokeIcons.whatsNew
                title: qsTranslate("SettingsPage", "What's new")
                Button {
                    text: qsTranslate("SettingsPage", "Open")
                    variant: "tonal"
                    size: "sm"
                    onClicked: Updater.openWhatsNew()
                }
            }
            Divider { width: parent.width; visible: Updater.canUpdate }
            ListRow {
                width: parent.width
                visible: Updater.canUpdate
                iconPath: Icons.refresh
                title: qsTranslate("SettingsPage", "Check for updates")
                description: Preferences.updateChannel === "nightly"
                             ? qsTranslate("SettingsPage", "Looks for a new build every hour, and tells your phone.")
                             : qsTranslate("SettingsPage", "Looks for a new release twice a day, and tells your phone.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Check for updates")
                    checked: Preferences.autoUpdate
                    onToggled: (on) => Preferences.autoUpdate = on
                }
            }
            ListRow {
                width: parent.width
                visible: Updater.canUpdate
                iconPath: StrokeIcons.moon
                title: qsTranslate("SettingsPage", "Update channel")
                description: (Preferences.updateChannel === "nightly"
                              ? qsTranslate("SettingsPage", "The newest fixes and features, sometimes with new bugs. If you go back to Stable, this PC waits for a newer release.")
                              : qsTranslate("SettingsPage", "Releases, tested and less often."))
                             + (Preferences.updateChannelShared
                                ? " " + qsTranslate("SettingsPage", "It's the same for everyone who uses NectarLink on this PC.")
                                : "")
                Segmented {
                    options: [
                        { value: "stable", label: qsTranslate("SettingsPage", "Stable") },
                        { value: "nightly", label: qsTranslate("SettingsPage", "Nightly") }
                    ]
                    value: Preferences.updateChannel
                    onPicked: (value) => Preferences.updateChannel = value
                }
            }
            ListRow {
                width: parent.width
                visible: Updater.canInstallUnattended
                enabled: Preferences.autoUpdate
                opacity: enabled ? 1 : 0.5
                iconPath: StrokeIcons.download
                title: qsTranslate("SettingsPage", "Install updates automatically")
                description: Updater.offForAnotherAccount && Preferences.installUpdates
                             ? qsTranslate("SettingsPage", "Another account on this PC turned this off.")
                             : qsTranslate("SettingsPage", "When nobody is using the PC and nothing is in progress.")
                Toggle {
                    label: qsTranslate("SettingsPage", "Install updates automatically")
                    checked: Preferences.installUpdates
                    onToggled: (on) => Preferences.installUpdates = on
                }
            }
        }
    }
}
