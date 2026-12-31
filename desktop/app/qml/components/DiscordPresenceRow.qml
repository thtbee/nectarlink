// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Sound and media: what's playing as the Discord status (#925),
// and the song's cover in it once that's on; both off by default. The rows
// exist only once the app has a Discord application
// (Preferences.discordPresenceAvailable), so search never finds a switch that
// isn't there.
Loader {
    id: discordRow
    readonly property bool available: Preferences.discordPresenceAvailable()
    active: available
    visible: active

    sourceComponent: Column {
        width: discordRow.width
        spacing: 0

        Glides {}
        Divider { width: parent.width }

        ListRow {
            id: row
            // settings:sound:discord-presence
            objectName: "discord-presence"
            width: parent.width
            iconPath: StrokeIcons.brandDiscord
            title: qsTr("Show what's playing in Discord")
            description: qsTr("Discord shows the title, the artist and the player to people who can see your status.")
            property string searchKeywords: qsTr("Discord status Rich Presence")
            Toggle {
                label: row.title
                checked: Preferences.discordPresence
                onToggled: (on) => Preferences.discordPresence = on
            }
        }

        // The cover has to be looked up online, so it's a choice of its own.
        Column {
            visible: Preferences.discordPresence
            width: parent.width
            spacing: 0

            Divider { width: parent.width }

            ListRow {
                id: coverRow
                // settings:sound:discord-cover
                objectName: "discord-cover"
                width: parent.width
                subRow: true
                title: qsTr("Show the song's cover")
                description: qsTr("To find it, NectarLink sends the title and artist to MusicBrainz, a public music database.")
                property string searchKeywords: qsTr("Discord album art")
                Toggle {
                    label: coverRow.title
                    checked: Preferences.discordCover
                    onToggled: (on) => Preferences.discordCover = on
                }
            }
        }
    }
}
