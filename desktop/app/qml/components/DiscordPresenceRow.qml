// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings › Sound and media: what's playing as the Discord status (#925),
// off by default. The row exists only once the app has a Discord
// application (Preferences.discordPresenceAvailable), so search never finds
// a switch that isn't there.
Loader {
    id: discordRow
    readonly property bool available: Preferences.discordPresenceAvailable()
    active: available
    visible: active

    sourceComponent: Column {
        width: discordRow.width
        spacing: 0

        Divider { width: parent.width }

        ListRow {
            id: row
            // settings:sound:discord-presence
            objectName: "discord-presence"
            width: parent.width
            iconPath: StrokeIcons.brandDiscord
            title: qsTr("Show what's playing in Discord")
            description: qsTr("Discord shows the title and artist to people who can see your status.")
            property string searchKeywords: qsTr("Discord status Rich Presence")
            Toggle {
                label: row.title
                checked: Preferences.discordPresence
                onToggled: (on) => Preferences.discordPresence = on
            }
        }
    }
}
