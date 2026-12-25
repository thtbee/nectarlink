// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Sound and display's levels (#1447): each goes to the phone under its own
// name, and what the phone can't change is greyed with why.
Item {
    id: root
    width: 400
    height: 700

    readonly property var can: ({ state: "available" })
    readonly property var update: ({ state: "locked", action: "updateApp", target: "phone" })
    readonly property var needsDnd: ({ state: "locked", action: "grantPermission", target: "dnd_access" })
    readonly property var needsSettings: ({ state: "locked", action: "grantPermission", target: "write_settings" })

    function phone(changes) {
        return Object.assign({
            dnd: false, ringer: "ring", volume: 60, brightness: 40, wifi: true, bluetooth: true,
            ring_volume: 70, notification_volume: 50, alarm_volume: 90, auto_brightness: true
        }, changes || {})
    }

    Component {
        id: levelsComponent
        HomeSoundLevels {
            width: 360
            deviceId: "phone1"
            deviceName: "Pixel 9"
            phoneState: root.phone()
            volumeFeature: root.can
            volumesFeature: root.can
            dndFeature: root.can
            brightnessFeature: root.can
            autoBrightnessFeature: root.can
        }
    }

    TestCase {
        name: "HomeSoundLevels"
        when: windowShown

        function init() {
            AppController.phoneToggleCalls = []
        }

        function make(properties) {
            const levels = createTemporaryObject(levelsComponent, root, properties || {})
            verify(levels)
            return levels
        }

        function shownChips(levels) {
            const chips = ["volume", "ringVolume", "notificationVolume", "alarmVolume", "brightness"]
                .filter(name => findChild(findChild(levels, name), "lock").visible)
            return findChild(levels, "autoLock").visible ? chips.concat(["auto"]) : chips
        }

        function test_each_level_shows_the_phones_and_goes_there_data() {
            return [
                { tag: "volume", id: "volume", shows: 60 },
                { tag: "ringVolume", id: "ring_volume", shows: 70 },
                { tag: "notificationVolume", id: "notification_volume", shows: 50 },
                { tag: "alarmVolume", id: "alarm_volume", shows: 90 },
                { tag: "brightness", id: "brightness", shows: 40 }
            ]
        }

        function test_each_level_shows_the_phones_and_goes_there(data) {
            const slider = findChild(make(), data.tag)
            verify(slider.available)
            compare(slider.shownValue, data.shows)
            slider.set(20)
            compare(AppController.phoneToggleCalls, [["phone1", data.id, "20"]])
            compare(slider.shownValue, 20, "held until the phone answers")
        }

        function test_automatic_brightness_switches_and_goes_back_when_refused() {
            const toggle = findChild(make(), "autoBrightness")
            verify(toggle.enabled)
            verify(toggle.shownOn)
            mouseClick(toggle)
            compare(AppController.phoneToggleCalls, [["phone1", "auto_brightness", "false"]])
            verify(!toggle.shownOn)
            AppController.phoneToggleFailed("phone2", "auto_brightness")
            verify(!toggle.shownOn, "another phone's")
            AppController.phoneToggleFailed("phone1", "auto_brightness")
            verify(toggle.shownOn)
        }

        function test_an_older_phone_says_to_update_once() {
            const levels = make({
                phoneState: { dnd: false, ringer: "ring", volume: 60, brightness: 40 },
                volumesFeature: root.update,
                autoBrightnessFeature: root.update
            })
            for (const name of ["ringVolume", "notificationVolume", "alarmVolume"]) {
                verify(!findChild(levels, name).available, name)
                verify(!findChild(levels, name).known, name)
            }
            verify(findChild(levels, "volume").available)
            verify(findChild(levels, "brightness").available)
            verify(!findChild(levels, "autoBrightness").enabled)
            verify(!findChild(levels, "noAuto").visible)
            compare(shownChips(levels), ["alarmVolume", "auto"])
        }

        function test_silent_without_do_not_disturb_access_says_so() {
            const levels = make({ phoneState: root.phone({ ringer: "silent", ring_volume: 0 }), dndFeature: root.needsDnd })
            verify(!findChild(levels, "ringVolume").available)
            verify(findChild(levels, "alarmVolume").available)
            compare(shownChips(levels), ["ringVolume"])
            levels.dndFeature = root.can
            verify(findChild(levels, "ringVolume").available, "with the access, turning it up rings again")
        }

        function test_notifications_wait_for_the_ringer() {
            const levels = make({ phoneState: root.phone({ ringer: "vibrate" }) })
            const slider = findChild(levels, "notificationVolume")
            verify(!slider.available)
            verify(findChild(slider, "note").visible)
            verify(findChild(levels, "ringVolume").available)
            levels.phoneState = root.phone()
            verify(slider.available)
            verify(!findChild(slider, "note").visible)
            compare(shownChips(levels), [])
        }

        function test_brightness_without_the_permission_says_so_once() {
            const levels = make({ brightnessFeature: root.needsSettings, autoBrightnessFeature: root.needsSettings })
            verify(!findChild(levels, "autoBrightness").enabled)
            compare(shownChips(levels), ["brightness"])
        }

        function test_a_phone_without_automatic_brightness_says_so() {
            const levels = make({ phoneState: root.phone({ auto_brightness: null }) })
            verify(!findChild(levels, "autoBrightness").enabled)
            const why = findChild(levels, "noAuto")
            verify(why.visible)
            verify(why.text.indexOf("Pixel 9") >= 0)
        }
    }
}
