// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Tray Now playing flyout (#657): shows the active track via Home's NowPlaying
// card, emits transport commands from its buttons, and closes on Esc.
Item {
    id: root
    width: 400
    height: 300

    MediaFlyoutWindow {
        id: flyout
        transientParent: null

        SignalSpy { id: closedSpy; target: flyout; signalName: "closeRequested" }

        function findAll(item, predicate, out) {
            const list = out || []
            if (!item)
                return list
            if (predicate(item))
                list.push(item)
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++)
                findAll(kids[i], predicate, list)
            return list
        }

        function findByText(text) {
            return findAll(flyout.contentItem, (it) => it.visible && it.text === text)
        }

        function findByAccessibleName(name) {
            return findAll(flyout.contentItem, (it) => it.visible && it.Accessible && it.Accessible.name === name)
        }

        function addTrack(device, player, appName, title, artist, playing) {
            MediaList.append({
                deviceId: device,
                playerId: player,
                app: appName,
                title: title,
                artist: artist,
                playing: playing,
                duration: 180000,
                position: 30000,
                positionAt: Date.now(),
                art: "",
                canPlay: true,
                canPause: true,
                canNext: true,
                canPrevious: true,
                volumeSteps: false,
                canSeek: true
            })
            MediaList.revision++
        }

        TestCase {
            name: "MediaFlyoutWindow"
            when: windowShown

            function init() {
                MediaList.clear()
                MediaList.lastCommands = []
                MediaList.canOpenApp = false
                MediaList.revision++
                ClipboardOverlays.mediaFlyoutOpen = true
                ClipboardOverlays.mediaFlyoutHover = false
                ClipboardOverlays.mediaFlyoutNoActivate = false
                ClipboardOverlays.closeFlyoutCalls = 0
                ClipboardOverlays.lastCloseFromFocusLoss = false
                ClipboardOverlays.activateFlyoutCalls = 0
                flyout.dismissed = false
                flyout.noActivate = false
                flyout.selection.preferredMediaSource = ""
                flyout.selection.pickedLocalPlayer = ""
                flyout.selection.pickedPhone = ""
                Preferences.mediaView = "player"
                Preferences.mediaSolidColour = false
                closedSpy.clear()
            }

            function test_shows_standby_when_nothing_is_playing() {
                compare(flyout.selection.activeMediaRow, -1)
                verify(flyout.findByText("Nothing playing").length > 0)
            }

            function test_shows_track_and_buttons_emit_actions() {
                flyout.addTrack("phone-1", "com.spotify", "Spotify", "Golden Hour", "JVKE", true)
                waitForRendering(flyout.contentItem, 500)

                compare(flyout.selection.activeMediaRow, 0)
                verify(flyout.findByText("Golden Hour").length > 0, "track title is shown")

                const prevBtn = flyout.findByAccessibleName("Previous")[0]
                const pauseBtn = flyout.findByAccessibleName("Pause")[0]
                const nextBtn = flyout.findByAccessibleName("Next")[0]
                verify(prevBtn !== undefined, "Previous button present")
                verify(pauseBtn !== undefined, "Pause button present")
                verify(nextBtn !== undefined, "Next button present")

                mouseClick(prevBtn)
                mouseClick(pauseBtn)
                mouseClick(nextBtn)

                compare(MediaList.lastCommands.length, 3)
                compare(MediaList.lastCommands[0].device, "phone-1")
                compare(MediaList.lastCommands[0].player, "com.spotify")
                compare(MediaList.lastCommands[0].action, "previous")
                compare(MediaList.lastCommands[1].action, "pause")
                compare(MediaList.lastCommands[2].action, "next")
            }

            function test_a_hover_flyout_is_promoted_by_a_click_but_never_by_closing() {
                flyout.noActivate = true
                ClipboardOverlays.mediaFlyoutHover = true
                ClipboardOverlays.mediaFlyoutNoActivate = true

                // The hover timeout closes it: it stays unactivated on the way out.
                flyout.dismiss(false)
                compare(ClipboardOverlays.closeFlyoutCalls, 1)
                compare(ClipboardOverlays.mediaFlyoutNoActivate, false)
                compare(flyout.noActivate, true, "closing doesn't take focus")

                // Once dismissed, no-activate going off doesn't promote it, even
                // before the app has closed it.
                ClipboardOverlays.mediaFlyoutOpen = true
                ClipboardOverlays.mediaFlyoutNoActivate = true
                ClipboardOverlays.mediaFlyoutNoActivate = false
                compare(flyout.noActivate, true)

                // While open, a click on the tray icon does promote it.
                flyout.dismissed = false
                ClipboardOverlays.mediaFlyoutNoActivate = true
                ClipboardOverlays.mediaFlyoutNoActivate = false
                compare(flyout.noActivate, false, "promoted")
            }

            // The all-players list (#869): the window grows with it, up to three rows.
            function test_the_list_grows_the_flyout_up_to_three_rows() {
                flyout.addTrack("phone-1", "com.music", "Music", "Phone song", "A", true)
                flyout.addTrack("local", "aimp", "AIMP", "Night Drive", "Synth", false)
                waitForRendering(flyout.contentItem, 500)
                tryCompare(flyout.selection, "activeMediaRow", 0)
                wait(400)
                const single = flyout.height
                Preferences.mediaView = "list"
                waitForRendering(flyout.contentItem, 500)
                tryVerify(() => flyout.height > single + 40, 2000, "one row adds to the height")
                verify(flyout.findByText("Night Drive").length > 0)

                for (let i = 0; i < 4; i++)
                    flyout.addTrack("local", "p" + i, "Player " + i, "Track " + i, "", false)
                waitForRendering(flyout.contentItem, 500)
                const list = flyout.findAll(flyout.contentItem, (it) => it.objectName === "otherPlayersList" && it.visible)[0]
                verify(list !== undefined)
                compare(list.count, 5)
                compare(list.height, 3 * 48, "three rows, the rest scroll")
                verify(list.interactive)
            }

            function test_picking_a_second_phone_player_from_the_list() {
                flyout.addTrack("phone-1", "com.music", "Music", "Phone song", "A", true)
                flyout.addTrack("phone-1", "com.podcasts", "Podcasts", "Episode", "B", false)
                Preferences.mediaView = "list"
                waitForRendering(flyout.contentItem, 500)
                compare(flyout.selection.activeMediaRow, 0)
                const row = flyout.findAll(flyout.contentItem, (it) => it.visible && it.name === "Episode" && it.where !== undefined)[0]
                verify(row !== undefined, "the second phone player is listed")
                mouseClick(row, 60, row.height / 2)
                tryCompare(flyout.selection, "activeMediaRow", 1)
                verify(flyout.findByText("Phone song").length > 0, "the first one moves into the list")
            }

            function test_plain_gives_the_panel_the_apps_colour() {
                const panel = flyout.findAll(flyout.contentItem, (it) => it.objectName === "flyoutPanel")[0]
                verify(panel !== undefined)
                verify(Qt.colorEqual(panel.color, Theme.surface))
                Preferences.mediaSolidColour = true
                verify(!Qt.colorEqual(panel.color, Theme.surface), "a calm accent-tinted surface")
                Preferences.theme = "graphite"
                verify(Qt.colorEqual(panel.color, Theme.surface), "Graphite stays neutral")
                Preferences.theme = "bloom"
            }

            function test_esc_closes_the_flyout() {
                flyout.addTrack("local", "aimp", "AIMP", "Night Drive", "Synth", true)
                waitForRendering(flyout.contentItem, 500)

                flyout.requestActivate()
                tryVerify(() => flyout.active)
                flyout.keyFocusItem.forceActiveFocus()
                tryVerify(() => flyout.keyFocusItem.activeFocus)
                keyClick(Qt.Key_Escape)

                compare(closedSpy.count, 1)
                compare(closedSpy.signalArguments[0][0], false)
                compare(ClipboardOverlays.closeFlyoutCalls, 1)
                compare(ClipboardOverlays.mediaFlyoutOpen, false)
            }

            function test_open_source_app_sends_command_and_closes_flyout() {
                MediaList.canOpenApp = true
                flyout.addTrack("local", "Spotify.exe", "Spotify", "Golden Hour", "JVKE", true)
                waitForRendering(flyout.contentItem, 500)

                const openBtn = flyout.findByAccessibleName("Open Spotify")[0]
                verify(openBtn !== undefined, "Open Spotify button present")
                mouseClick(openBtn)

                compare(MediaList.lastCommands.length, 1)
                compare(MediaList.lastCommands[0].device, "local")
                compare(MediaList.lastCommands[0].player, "Spotify.exe")
                compare(MediaList.lastCommands[0].action, "open_app")
                compare(closedSpy.count, 1)
                compare(ClipboardOverlays.mediaFlyoutOpen, false)
            }
        }
    }
}
