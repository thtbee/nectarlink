// SPDX-License-Identifier: GPL-3.0-or-later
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

        function addTrack(device, player, appName, title, artist, playing, durationMs) {
            MediaList.append({
                deviceId: device,
                playerId: player,
                app: appName,
                title: title,
                artist: artist,
                playing: playing,
                duration: durationMs === undefined ? 180000 : durationMs,
                position: 30000,
                positionAt: Date.now(),
                art: "",
                canPlay: true,
                canPause: true,
                canNext: true,
                canPrevious: true,
                canSeek: durationMs === undefined ? true : durationMs > 0
            })
            MediaList.revision++
        }

        TestCase {
            name: "MediaFlyoutWindow"
            when: windowShown

            function init() {
                MediaList.clear()
                MediaList.lastCommands = []
                MediaList.revision++
                AppController.mediaFlyoutOpen = true
                AppController.mediaFlyoutHover = false
                AppController.mediaFlyoutNoActivate = false
                AppController.closeFlyoutCalls = 0
                AppController.lastCloseFromFocusLoss = false
                AppController.activateFlyoutCalls = 0
                flyout.dismissed = false
                flyout.noActivate = false
                flyout.selection.preferredMediaSource = ""
                flyout.selection.pickedLocalPlayer = ""
                closedSpy.clear()
            }

            function test_shows_standby_when_nothing_is_playing() {
                compare(flyout.selection.activeMediaRow, -1)
                verify(flyout.findByText("Nothing playing").length > 0)
            }

            function test_shows_track_and_buttons_emit_actions() {
                flyout.addTrack("phone-1", "com.spotify", "Spotify", "Golden Hour", "JVKE", true)
                waitForRendering(flyout.contentItem)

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
                AppController.mediaFlyoutHover = true
                AppController.mediaFlyoutNoActivate = true

                // The hover timeout closes it: it stays unactivated on the way out.
                flyout.dismiss(false)
                compare(AppController.closeFlyoutCalls, 1)
                compare(AppController.mediaFlyoutNoActivate, false)
                compare(flyout.noActivate, true, "closing doesn't take focus")

                // Once dismissed, no-activate going off doesn't promote it, even
                // before the app has closed it.
                AppController.mediaFlyoutOpen = true
                AppController.mediaFlyoutNoActivate = true
                AppController.mediaFlyoutNoActivate = false
                compare(flyout.noActivate, true)

                // While open, a click on the tray icon does promote it.
                flyout.dismissed = false
                AppController.mediaFlyoutNoActivate = true
                AppController.mediaFlyoutNoActivate = false
                compare(flyout.noActivate, false, "promoted")
            }

            function test_esc_closes_the_flyout() {
                flyout.addTrack("local", "aimp", "AIMP", "Night Drive", "Synth", true)
                waitForRendering(flyout.contentItem)

                flyout.requestActivate()
                tryVerify(() => flyout.active)
                flyout.keyFocusItem.forceActiveFocus()
                tryVerify(() => flyout.keyFocusItem.activeFocus)
                keyClick(Qt.Key_Escape)

                compare(closedSpy.count, 1)
                compare(closedSpy.signalArguments[0][0], false)
                compare(AppController.closeFlyoutCalls, 1)
                compare(AppController.mediaFlyoutOpen, false)
            }

            function test_controls_stay_aligned_when_switching_to_source_without_progress_bar() {
                flyout.addTrack("local", "spotify", "Spotify", "Golden Hour", "JVKE", true, 180000)
                flyout.addTrack("local", "vlc", "VLC", "Local Stream", "Artist", false, -1)
                waitForRendering(flyout.contentItem)

                const heightWithProgress = flyout.height
                const pauseWithProgress = flyout.findByAccessibleName("Pause")[0]
                verify(pauseWithProgress !== undefined)
                const yWithProgress = pauseWithProgress.mapToItem(flyout.contentItem, 0, 0).y

                flyout.selection.pickedLocalPlayer = "vlc"
                waitForRendering(flyout.contentItem)

                const playWithoutProgress = flyout.findByAccessibleName("Play")[0]
                verify(playWithoutProgress !== undefined)
                compare(flyout.height, heightWithProgress)
                compare(playWithoutProgress.mapToItem(flyout.contentItem, 0, 0).y, yWithProgress)
            }
        }
    }
}
