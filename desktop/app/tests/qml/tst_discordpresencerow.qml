// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Sound and media › Show what's playing in Discord (#925): no row
// at all until the app has a Discord application, then a switch that's off
// by default and turns the status on and off, and with it on, one for the
// song's cover, off by default too.
Item {
    id: root
    width: 640
    height: 360

    DiscordPresenceRow {
        id: row
        width: parent.width
    }

    TestCase {
        name: "DiscordPresenceRow"
        when: windowShown

        // Rows that just changed are laid out before the next frame: a click
        // before that lands where the item was.
        function clickSettled(item) {
            waitForPolish(item.Window.window)
            mouseClick(item)
        }

        function init() {
            Preferences.discordPresence = false
            Preferences.discordCover = false
            Preferences.stubDiscordAvailable = false
        }

        function toggleNamed(name) {
            let found = null
            const find = (item) => {
                for (let i = 0; i < item.children.length; i++) {
                    const c = item.children[i]
                    if (c.Accessible.role === Accessible.CheckBox && c.Accessible.name === name)
                        found = c
                    find(c)
                }
            }
            find(row)
            return found
        }

        function test_no_row_without_a_discord_application() {
            verify(!row.visible)
            compare(row.item, null, "nothing for Settings search to find")
            compare(toggleNamed("Show what's playing in Discord"), null)
        }

        function test_off_by_default_and_the_switch_turns_it_on_and_off() {
            Preferences.stubDiscordAvailable = true
            tryVerify(() => row.item !== null)
            verify(row.visible)
            verify(row.height > 0)
            const toggle = toggleNamed("Show what's playing in Discord")
            verify(toggle !== null)
            verify(!toggle.checked)
            clickSettled(toggle)
            verify(Preferences.discordPresence)
            clickSettled(toggle)
            verify(!Preferences.discordPresence)
        }

        function test_the_cover_is_a_choice_of_its_own_while_the_status_is_on() {
            Preferences.stubDiscordAvailable = true
            tryVerify(() => row.item !== null)
            const cover = toggleNamed("Show the song's cover")
            verify(cover !== null)
            verify(!cover.visible, "nothing to add a cover to")
            Preferences.discordPresence = true
            tryVerify(() => cover.visible)
            verify(!cover.checked, "the status alone looks nothing up")
            clickSettled(cover)
            verify(Preferences.discordCover)
            verify(Preferences.discordPresence)
            clickSettled(cover)
            verify(!Preferences.discordCover)
        }

        function test_the_cover_row_says_what_is_sent_and_where() {
            Preferences.stubDiscordAvailable = true
            Preferences.discordPresence = true
            tryVerify(() => row.item !== null)
            const cover = findChild(row, "discord-cover")
            verify(cover !== null)
            verify(cover.description.includes("title and artist"))
            verify(cover.description.includes("MusicBrainz"))
        }
    }
}
