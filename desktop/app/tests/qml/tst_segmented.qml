// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// A Segmented follows its value and its options as they change, as the
// webcam's resolution choice does when the phone's camera can't do 4K.
Item {
    id: root
    width: 400
    height: 260

    property bool uhd: true
    property int size: 125

    Segmented {
        id: choice
        options: [
            { value: "720", label: "720p" },
            { value: "1080", label: "1080p" }
        ].concat(root.uhd ? [{ value: "2160", label: "4K" }] : [])
        value: "2160"
    }

    Segmented {
        id: numbers
        y: 50
        options: [
            { value: 100, label: "100%" },
            { value: 125, label: "125%" }
        ]
        value: root.size
    }

    Segmented {
        id: wrapped
        y: 100
        maxWidth: 260
        options: [
            { value: "sim1", label: "SIM 1 · JIO 4G | Jio" },
            { value: "sim2", label: "SIM 2 · Airtel" },
            { value: "whatsapp", label: "WhatsApp" }
        ]
        value: "sim1"
    }

    SignalSpy {
        id: picked
        target: choice
        signalName: "picked"
    }

    SignalSpy {
        id: wrappedPicked
        target: wrapped
        signalName: "picked"
    }

    TestCase {
        name: "Segmented"
        when: windowShown

        function init() {
            root.uhd = true
            choice.value = "2160"
            picked.clear()
            wrapped.maxWidth = 260
            wrapped.options = [
                { value: "sim1", label: "SIM 1 · JIO 4G | Jio" },
                { value: "sim2", label: "SIM 2 · Airtel" },
                { value: "whatsapp", label: "WhatsApp" }
            ]
            wrapped.value = "sim1"
            wrappedPicked.clear()
        }

        function test_a_number_is_selected_too() {
            compare(numbers.selectedIndex, 1)
            verify(numbers.selectedItem !== null)
            root.size = 100
            compare(numbers.selectedIndex, 0)
        }

        function test_the_value_is_selected() {
            compare(choice.selectedIndex, 2)
            verify(choice.selectedItem !== null)
        }

        function test_options_that_go_take_their_choice_with_them() {
            root.uhd = false
            compare(choice.options.length, 2)
            compare(choice.selectedIndex, -1, "nothing selected while the value isn't offered")
            choice.value = "1080"
            compare(choice.selectedIndex, 1)
            root.uhd = true
            compare(choice.options.length, 3)
            compare(choice.selectedIndex, 1, "the choice stays when an option comes back")
        }

        function test_a_click_picks_its_option() {
            const first = choice.selectedItem.parent.children[0]
            mouseClick(first)
            compare(picked.count, 1)
            compare(picked.signalArguments[0][0], "720")
            compare(choice.value, "2160", "the value is the owner's to change")
        }

        function test_long_options_wrap_inside_max_width() {
            waitForRendering(wrapped)
            verify(wrapped.unwrappedWidth > wrapped.maxWidth, "options are wider than the container before wrapping")
            verify(wrapped.width <= wrapped.maxWidth, "wrapped width fits inside maxWidth")
            verify(wrapped.height > wrapped.singleHeight, "options wrapped onto more than one line")

            const flow = wrapped.selectedItem.parent
            let maxY = 0
            for (let i = 0; i < wrapped.options.length; i++) {
                const item = flow.children[i]
                verify(flow.x + item.x >= 0, "option stays past left edge")
                verify(flow.x + item.x + item.width <= wrapped.width, "option stays inside Segmented")
                verify(flow.x + item.x + item.width <= wrapped.maxWidth, "option stays inside maxWidth")
                if (item.y > maxY) maxY = item.y
            }
            verify(maxY > 0, "at least one option wrapped to a lower line")

            // Clicking a wrapped option still picks it.
            const last = flow.children[2]
            mouseClick(last)
            compare(wrappedPicked.count, 1)
            compare(wrappedPicked.signalArguments[0][0], "whatsapp")
        }

        function test_oversized_label_elides_and_recovers_when_widened() {
            wrapped.options = [
                { value: "sim1", label: "SIM 1 · Very Long International Carrier Name 5G" },
                { value: "sim2", label: "SIM 2 · Airtel" }
            ]
            wrapped.maxWidth = 160
            waitForRendering(wrapped)

            verify(wrapped.width <= wrapped.maxWidth, "oversized option stays inside maxWidth")
            const flow = wrapped.selectedItem.parent
            const first = flow.children[0]
            verify(flow.x + first.x + first.width <= wrapped.maxWidth, "clamped option stays inside maxWidth")

            // Find the Txt label inside the first option and confirm it elided.
            let label = null
            for (let i = 0; i < first.children.length; i++) {
                if (first.children[i].truncated !== undefined) {
                    label = first.children[i]
                    break
                }
            }
            verify(label !== null)
            verify(label.truncated, "long label elides instead of overflowing")

            // Widening restores the full single-line layout.
            wrapped.maxWidth = wrapped.unwrappedWidth + 20
            waitForRendering(wrapped)
            compare(wrapped.height, wrapped.singleHeight, "returns to one line when space allows")
            verify(!label.truncated, "label is no longer elided once there is room")
        }
    }
}
