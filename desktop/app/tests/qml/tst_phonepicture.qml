// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The phone picture on Home (Settings › Appearance › Phone picture): the
// theme's look by default, or a picture under a dark scrim that keeps the
// battery ring readable, faded in when it changes; and the Settings row's
// three choices.
Item {
    id: root
    width: 640
    height: 480

    // Two tiny pictures: a light grey one (the hard case for white text) and a blue one.
    readonly property string light: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAD0lEQVR4nGP4gAQYiOMAAJJwLQEGpjM1AAAAAElFTkSuQmCC"
    readonly property string blue: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAEElEQVR4nGOQizoBRwzEcQD9oxQB2jyOrgAAAABJRU5ErkJggg=="

    PhoneFront {
        id: front
        slotHeight: 156
        animate: false
        battery: 64
        charging: true
        statusText: "~1h to full"
        screenData: ({ aspect: 0.45 })
        kind: "phone"
    }

    PhonePictureRow {
        id: row
        y: 170
        width: 600
    }

    TestCase {
        name: "PhonePicture"
        when: windowShown

        function init() {
            Theme.opening = false
            front.animate = false
            front.picture = ""
            Appearance.reduceMotion = true
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.phonePicture = "theme"
            PhonePicture.custom = ""
            PhonePicture.busy = false
            PhonePicture.problem = ""
            PhonePicture.statuses = ({})
            PhonePicture.picked = []
            DeviceList.clear()
            tryCompare(front.wallpaper, "visible", false)
        }

        function cleanup() {
            DeviceList.clear()
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Appearance.reduceMotion = true
        }

        // ---- Home's phone ----

        function test_by_default_the_screen_is_the_themes() {
            verify(!front.showsPicture)
            verify(!front.wallpaper.visible)
            compare(front.scrim.opacity, 0)
        }

        // The main window comes on screen with the picture there, not fading in.
        function test_in_a_window_being_opened_it_doesnt_fade_in() {
            Appearance.reduceMotion = false
            front.animate = true
            Theme.opening = true
            front.picture = root.light
            tryVerify(() => front.showsPicture)
            compare(front.wallpaper.coverage, 1, "whole as soon as it's there")
            verify(!front.pictureLoading)
            verify(front.wallpaper.front.sourceSize.width > 0, "read at the size it's shown at")
            Theme.opening = false
            verify(front.wallpaper.fades, "later ones fade as before")
        }

        function test_hive_keeps_its_comb_until_a_picture_covers_it() {
            Preferences.theme = "hive"
            waitForRendering(front, 500)
            verify(!front.showsPicture)
            front.picture = root.blue
            tryVerify(() => front.showsPicture)
            compare(front.wallpaper.coverage, 1)
        }

        function test_themes_data() {
            return [
                { tag: "bloom light", theme: "bloom", mode: "light" },
                { tag: "bloom dark", theme: "bloom", mode: "dark" },
                { tag: "graphite light", theme: "graphite", mode: "light" },
                { tag: "graphite dark", theme: "graphite", mode: "dark" },
                { tag: "hive light", theme: "hive", mode: "light" },
                { tag: "hive dark", theme: "hive", mode: "dark" }
            ]
        }
        function test_themes(data) {
            // Over a picture the screen is dark under its scrim in every theme,
            // and what's drawn on it is light.
            Preferences.theme = data.theme
            Preferences.colorMode = data.mode
            front.picture = root.light
            tryVerify(() => front.showsPicture, 2000, "the picture shows")
            verify(front.wallpaper.visible)
            compare(front.scrim.opacity, 1)
            compare(String(front.art.screenInk), "#ffffff")
            verify(!front.art.lightScreen, "the wells under the ring stay dark glass")
            // The scrim is never thin, so white reads on a white wallpaper.
            const stops = front.scrim.gradient.stops
            verify(stops.length > 0)
            for (let i = 0; i < stops.length; i++)
                verify(stops[i].color.a >= 0.3, "stop " + i + " alpha " + stops[i].color.a)
            // The picture has the screen's corners.
            compare(front.wallpaper.x, front.art.bezel)
            compare(front.wallpaper.width, front.art.innerW)
            compare(front.wallpaper.height, front.art.innerH)
        }

        function test_the_screen_goes_back_to_the_theme() {
            front.picture = root.blue
            tryVerify(() => front.showsPicture)
            front.picture = ""
            tryCompare(front.wallpaper, "visible", false)
            verify(!front.showsPicture)
            compare(front.scrim.opacity, 0)
        }

        function test_a_new_picture_fades_in_over_the_one_before() {
            front.picture = root.light
            tryVerify(() => front.showsPicture)
            const before = front.wallpaper.front
            front.animate = true
            Appearance.reduceMotion = false
            verify(front.wallpaper.fades)
            front.picture = root.blue
            // The one before stays until the new one has loaded, and the screen
            // is never bare in between.
            tryVerify(() => front.wallpaper.front !== before, 2000, "the new one comes to the front")
            compare(front.wallpaper.front.url, root.blue)
            let lowest = 1
            for (let i = 0; i < 20; i++) {
                lowest = Math.min(lowest, front.wallpaper.coverage)
                wait(20)
            }
            verify(lowest >= 0.45, "covered " + lowest)
            tryCompare(before, "opacity", 0, 2000)
            compare(front.wallpaper.front.opacity, 1)
        }

        function test_reduced_motion_swaps_at_once() {
            front.picture = root.light
            tryVerify(() => front.showsPicture)
            front.animate = true
            Appearance.reduceMotion = true
            verify(!front.wallpaper.fades)
            const before = front.wallpaper.front
            front.picture = root.blue
            tryVerify(() => front.wallpaper.front !== before)
            // No fade: the old one is gone the moment the new one is in front.
            compare(before.opacity, 0)
            compare(front.wallpaper.front.opacity, 1)
        }

        // ---- Settings › Appearance › Phone picture ----

        function test_the_three_choices() {
            compare(row.choice.options.length, 3)
            compare(row.choice.options[0].value, "theme")
            compare(row.choice.options[1].value, "wallpaper")
            compare(row.choice.options[2].value, "custom")
            compare(row.choice.value, "theme")
            compare(row.mode, "theme")

            row.choose("wallpaper")
            compare(Preferences.phonePicture, "wallpaper")
            compare(row.choice.value, "wallpaper")

            row.choose("theme")
            compare(Preferences.phonePicture, "theme")
        }

        function test_an_unknown_choice_reads_as_the_theme() {
            Preferences.phonePicture = "photo"
            compare(row.mode, "theme")
            compare(row.choice.value, "theme")
        }

        function test_custom_with_a_picture_already_picked_is_chosen_at_once() {
            PhonePicture.custom = root.blue
            row.choose("custom")
            compare(Preferences.phonePicture, "custom")
            verify(row.customPreview.visible)
            compare(row.choice.options[2].label, "Custom image")
        }

        function test_custom_without_a_picture_asks_for_one_first() {
            compare(row.choice.options[2].label, "Custom image…")
            verify(!row.customPreview.visible)
        }

        function test_a_first_picture_is_chosen_once_its_ready() {
            row.pendingCustom = true
            PhonePicture.problem = "unreadable"
            verify(!row.pendingCustom, "a picture that couldn't be read isn't chosen")
            compare(Preferences.phonePicture, "theme")

            PhonePicture.problem = ""
            row.pendingCustom = true
            PhonePicture.custom = root.light
            verify(!row.pendingCustom)
            compare(Preferences.phonePicture, "custom")
        }

        function test_with_the_wallpaper_chosen_it_says_which_phones_cant_and_why() {
            DeviceList.append({ deviceId: "old", name: "Old phone", kind: "phone", os: "android" })
            DeviceList.append({ deviceId: "play", name: "Play phone", kind: "phone", os: "android" })
            DeviceList.append({ deviceId: "fine", name: "Pixel", kind: "phone", os: "android" })
            DeviceList.append({ deviceId: "pc", name: "Desk", kind: "desktop", os: "windows" })
            PhonePicture.statuses = ({ old: "old", play: "store", pc: "old" })
            DeviceList.revision++
            compare(row.notes.length, 0, "nothing to say while the theme's look is chosen")

            Preferences.phonePicture = "wallpaper"
            compare(row.notes.length, 2)
            compare(row.notes[0].name, "Old phone")
            compare(row.notes[0].text, "Needs NectarLink 0.1.7 on the phone.")
            compare(row.notes[1].name, "Play phone")
            verify(row.notes[1].text.indexOf("Google Play") >= 0)
        }

        function test_every_reason_has_words() {
            for (const status of ["old", "pc_off", "off", "access", "store", "live", "none", "waiting", "offline"])
                verify(row.reason(status).length > 0, status)
            compare(row.reason(""), "")
            compare(row.reason("from a newer phone"), "")
        }

        function test_choosing_a_mode_clears_a_custom_image_error() {
            const listRow = findChild(row, "phonePictureRow")
            verify(listRow !== null)

            PhonePicture.problem = "too_big"
            verify(listRow.description.indexOf("64 MB") >= 0)

            // Switching to another mode clears the stale error.
            row.choose("wallpaper")
            compare(PhonePicture.problem, "")
            compare(Preferences.phonePicture, "wallpaper")
            verify(listRow.description.indexOf("64 MB") < 0)

            // Re-choosing the already-selected mode also clears the error.
            PhonePicture.problem = "unreadable"
            verify(listRow.description.indexOf("couldn't be read") >= 0)
            row.choose("wallpaper")
            compare(PhonePicture.problem, "")
            verify(listRow.description.indexOf("couldn't be read") < 0)
        }
    }
}
