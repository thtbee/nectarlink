// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// An IconButton's tooltip shows under its button, in the window's top
// layer, wherever the button sits (it once showed at the window's top-left).
Item {
    id: root
    width: 400
    height: 300

    Item {
        x: 120
        y: 90
        width: 200
        height: 100
        IconButton {
            id: button
            x: 40
            y: 20
            iconPath: Icons.pause
            label: "Pause"
        }
    }

    Component {
        id: freshButton
        IconButton {
            x: 20
            y: 220
            iconPath: Icons.pause
            label: "Pause"
        }
    }

    TestCase {
        name: "IconButton"
        when: windowShown

        function tooltipLoader(target) {
            for (let i = 0; i < target.children.length; i++) {
                const child = target.children[i]
                if (child.hasOwnProperty("sourceComponent"))
                    return child
            }
            return null
        }

        function visibleIcons(item) {
            let count = 0
            for (let i = 0; i < item.children.length; i++) {
                const child = item.children[i]
                if (!child.visible)
                    continue
                if (child.hasOwnProperty("name") && child.hasOwnProperty("filled"))
                    count++
                count += visibleIcons(child)
            }
            return count
        }

        // Most buttons are never hovered, so the tooltip is made on the first hover.
        function test_tooltip_is_made_on_first_hover() {
            const b = createTemporaryObject(freshButton, root)
            verify(b !== null)
            const loader = tooltipLoader(b)
            verify(loader !== null, "the button has a tooltip loader")
            compare(loader.item, null, "no tooltip before a hover")
            mouseMove(b, b.width / 2, b.height / 2)
            tryVerify(() => loader.item !== null && loader.item.visible && loader.item.opacity === 1,
                      3000, "the tooltip shows on hover")
            mouseMove(root, 5, 5)
            tryVerify(() => !loader.item.visible, 3000, "and hides when the pointer leaves")
        }

        // It once went away after 2.4 s and came straight back, over and over.
        function test_tooltip_stays_while_the_pointer_does() {
            const b = createTemporaryObject(freshButton, root)
            const loader = tooltipLoader(b)
            mouseMove(b, b.width / 2, b.height / 2)
            tryVerify(() => loader.item !== null && loader.item.opacity === 1, 3000)
            wait(2700)
            compare(loader.item.opacity, 1)
            mouseClick(b, b.width / 2, b.height / 2)
            tryVerify(() => !loader.item.visible, 2000)
            wait(600)
            verify(!loader.item.visible, "not again after a click")
            mouseMove(root, 5, 5)
        }

        // One icon is drawn, with or without text beside it.
        function test_draws_one_icon() {
            const b = createTemporaryObject(freshButton, root)
            compare(visibleIcons(b), 1, "icon only")
            b.text = "Pause"
            compare(visibleIcons(b), 1, "icon and text")
            verify(b.implicitWidth > 34, "the pill grows to fit its text")
        }

        function tooltip() {
            const layer = root.Window.contentItem
            for (let i = 0; i < layer.children.length; i++) {
                const child = layer.children[i]
                if (child.hasOwnProperty("shown") && child.hasOwnProperty("reposition"))
                    return child
            }
            return null
        }

        function test_tooltip_shows_under_its_button() {
            mouseMove(button, button.width / 2, button.height / 2)
            let tip = null
            tryVerify(() => { tip = tooltip(); return tip !== null && tip.visible && tip.opacity === 1 },
                      3000, "the tooltip shows")
            const under = button.mapToItem(root.Window.contentItem, button.width / 2, button.height)
            verify(Math.abs(tip.x + tip.width / 2 - under.x) <= 1, "centered on the button: " + tip.x)
            verify(tip.y >= under.y && tip.y <= under.y + 12, "just under the button: " + tip.y)
            mouseMove(root, 5, 5)
            tryVerify(() => !tip.visible, 3000, "the tooltip hides when the pointer leaves")
        }

        // The small dot for something new shows only while `dot` is set.
        function test_dot_shows_only_when_set() {
            function dotItem() {
                for (let i = 0; i < button.children.length; i++) {
                    const child = button.children[i]
                    if (child.width === 6 && child.height === 6)
                        return child
                }
                return null
            }
            const d = dotItem()
            verify(d !== null, "the button has a dot")
            button.dot = false
            tryVerify(() => !d.visible, 2000, "no dot by default")
            button.dot = true
            tryVerify(() => d.visible, 2000, "the dot shows when set")
            compare(button.Accessible.description, "New changes")
            button.dot = false
            tryVerify(() => !d.visible, 2000, "and goes again")
        }

        // 36 with a 20 px icon, or compact: 32 with 18. Both leave an even
        // margin, so the icon sits on whole pixels.
        function test_sizes_leave_the_icon_on_whole_pixels() {
            compare(button.implicitWidth, 36)
            compare(button.implicitHeight, 36)
            compare(button.iconSize, Theme.iconMd)
            button.compact = true
            compare(button.implicitWidth, 32)
            compare(button.implicitHeight, 32)
            compare(button.iconSize, Theme.iconSm)
            button.compact = false
        }
    }
}
