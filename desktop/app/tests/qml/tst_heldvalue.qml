// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A slider for the phone stays where it was put until the phone answers.
Item {
    id: root
    width: 300
    height: 200

    Component { id: valueComponent; HeldValue { actual: 20; interval: 150 } }
    Component {
        id: sliderComponent
        HomeToggleSlider {
            width: 200
            deviceId: "phone"
            toggleId: "volume"
            title: "Volume"
            phoneValue: 20
            feature: ({ state: "available" })
        }
    }
    Component { id: valueSliderComponent; ValueSlider { label: "Size" } }

    TestCase {
        name: "HeldValue"
        when: windowShown

        function test_holds_until_the_answer_is_close() {
            const v = createTemporaryObject(valueComponent, root)
            v.drag(50)
            v.actual = 51
            compare(v.shown, 50, "the pointer decides while it has it")
            v.set(65)
            v.actual = 30
            compare(v.shown, 65, "an older report")
            v.actual = 67
            compare(v.shown, 67, "the phone's nearest step")
        }

        function test_gives_up_without_an_answer() {
            const v = createTemporaryObject(valueComponent, root)
            v.set(65)
            compare(v.shown, 65)
            tryCompare(v, "shown", 20, 1000)
        }

        function test_a_phone_slider_does_not_jump_back() {
            const slider = createTemporaryObject(sliderComponent, root)
            slider.set(65)
            wait(500)
            compare(slider.shownValue, 65)
            slider.phoneValue = 67
            compare(slider.shownValue, 67)
        }

        function test_the_keyboards_focus_shows_on_every_slider() {
            const slider = createTemporaryObject(valueSliderComponent, root)
            const ring = findChild(slider, "sliderFocusRing")
            verify(!ring.visible)
            slider.forceActiveFocus(Qt.TabFocusReason)
            verify(ring.visible)
        }
    }
}
