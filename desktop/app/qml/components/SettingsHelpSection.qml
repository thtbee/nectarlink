// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Help and about: report a problem, guides and community.
SettingsSection {
    required property Item page

    settingsSection: "help"
    iconPath: page.category("help").icon
    title: page.sectionTitle("help")
    subtitle: page.category("help").subtitle
    groupLabel: page.groupLabelFor("help")
    onePage: page.onePage
    shown: page.sectionShown("help")
    isNew: page.newSections.indexOf("help") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("help")

    SettingsBody {
        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.warning
                    title: qsTranslate("SettingsPage", "Report a problem")
                    description: qsTranslate("SettingsPage", "Tell us what went wrong. You see the whole report before it goes anywhere.")
                    Button {
                        variant: "fill"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Start")
                        onClicked: Report.open()
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.messages
                    title: qsTranslate("SettingsPage", "Your reports")
                    description: qsTranslate("SettingsPage", "The reports you sent, the answers to them, and a place to reply without a GitHub account.")
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: Report.openConversations("")
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.compass
                    title: qsTranslate("SettingsPage", "Setup walkthrough")
                    description: qsTranslate("SettingsPage", "Re-open the setup guide.")
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: Preferences.restartWalkthrough()
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: Icons.book
                    title: qsTranslate("SettingsPage", "Features guide")
                    description: qsTranslate("SettingsPage", "What each feature needs and where to find it.")
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: AppController.currentPage = "guide"
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.desktop
                    title: qsTranslate("SettingsPage", "NectarLink %1").arg(AppController.version)
                    description: qsTranslate("SettingsPage", "This PC: %1").arg(AppController.deviceName)
                    Button {
                        variant: "outline"
                        size: "sm"
                        iconPath: Icons.folder
                        text: qsTranslate("SettingsPage", "Open logs")
                        onClicked: Qt.openUrlExternally(Diagnostics.logsUrl())
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "Community"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.brandDiscord
                    iconFilled: true
                    title: qsTranslate("SettingsPage", "Discord")
                    description: qsTranslate("SettingsPage", "Our server. Ask questions, share ideas and try new builds with others.")
                    Button {
                        objectName: "discordButton"
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: Links.open("discord")
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.brandX
                    iconFilled: true
                    title: "𝕏"
                    description: qsTranslate("SettingsPage", "Follow me. I post what's coming to NectarLink and other things I make.")
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: Links.open("x")
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.brandGitHub
                    iconFilled: true
                    title: qsTranslate("SettingsPage", "GitHub")
                    description: qsTranslate("SettingsPage", "Source code, issues and releases.")
                    Button {
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Open")
                        onClicked: Links.open("repo")
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.heart
                    title: qsTranslate("SettingsPage", "Support NectarLink")
                    description: qsTranslate("SettingsPage", "NectarLink is free and open source. If it makes your days a little easier, you can help keep it going.")
                    Button {
                        objectName: "supportButton"
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Support")
                        onClicked: Links.open("donate")
                    }
                }
            }
        }
    }
}
