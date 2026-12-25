// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A phone app in Settings › Notifications: its rule, its initial until its
// icon loads (#1072), and a menu by mouse or keyboard that takes it off the
// list (#1063), wired the way Settings wires it.
Item {
    id: root
    width: 560
    height: 320

    property string menuApp: ""

    NotificationAppRow {
        id: row
        width: 520
        app: "com.chat"
        name: "Chat"
        rule: "quiet"
        onRuleChosen: (rule) => NotificationList.setAppRule(row.app, rule)
        onMenuRequested: (x, y, byKeyboard) => {
            root.menuApp = row.app
            menu.openAt(row, x, y, [{ key: "remove", label: "Remove from list", danger: true }], byKeyboard)
        }
    }

    ContextMenu {
        id: menu
        onChosen: (key) => {
            if (key === "remove")
                NotificationList.removeApp(root.menuApp)
        }
    }

    SignalSpy {
        id: asked
        target: row
        signalName: "menuRequested"
    }

    TestCase {
        name: "NotificationAppRow"
        when: windowShown

        function init() {
            NotificationList.reset()
            asked.clear()
            menu.close()
            row.icon = ""
            row.rule = "quiet"
            row.onPc = false
        }

        // The choice's option with this label.
        function option(item, label) {
            for (let i = 0; i < item.children.length; i++) {
                const c = item.children[i]
                if (c.Accessible.role === Accessible.PageTab && c.Accessible.name === label)
                    return c
                const found = option(c, label)
                if (found)
                    return found
            }
            return null
        }

        function test_its_rule_is_chosen_and_sent() {
            const choice = findChild(row, "appRule")
            verify(choice !== null)
            compare(choice.value, "quiet")
            const hide = option(choice, "Hide")
            verify(hide !== null)
            waitForPolish(hide.Window.window)
            mouseClick(hide)
            compare(NotificationList.appRule("com.chat"), "hidden")
        }

        function test_not_when_open_is_offered_only_for_an_app_with_a_pc_version() {
            const choice = findChild(row, "appRule")
            verify(option(choice, "Not when open on PC") === null)
            row.onPc = true
            tryVerify(() => option(choice, "Not when open on PC") !== null)
            const open = option(choice, "Not when open on PC")
            waitForPolish(open.Window.window)
            mouseClick(open)
            compare(NotificationList.appRule("com.chat"), "notWhenOpen")
        }

        // Picked before, so it shows what's set.
        function test_not_when_open_shows_while_it_is_picked() {
            row.rule = "notWhenOpen"
            const choice = findChild(row, "appRule")
            tryVerify(() => option(choice, "Not when open on PC") !== null)
            compare(choice.selectedIndex, 2)
        }

        function test_the_initial_shows_without_an_icon() {
            const initial = findChild(row, "appInitial")
            verify(initial.visible)
            compare(initial.name, "Chat")
            verify(!findChild(row, "appIcon").visible)
        }

        function test_an_icon_that_fails_to_load_keeps_the_initial() {
            row.icon = "file:///no/such/icon.png"
            const image = findChild(row, "appIcon")
            tryVerify(() => image.status === Image.Error || image.status === Image.Null)
            verify(findChild(row, "appInitial").visible)
            verify(!image.visible)
        }

        function test_a_right_click_asks_for_its_menu() {
            mouseClick(row, 40, row.height / 2, Qt.RightButton)
            compare(asked.count, 1)
            compare(asked.signalArguments[0][2], false)
            verify(menu.opened)
        }

        function test_the_menu_key_and_shift_f10_ask_for_it_from_the_keyboard() {
            row.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Menu)
            compare(asked.count, 1)
            compare(asked.signalArguments[0][2], true)
            menu.close()
            row.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_F10, Qt.ShiftModifier)
            compare(asked.count, 2)
        }

        function test_remove_from_the_keyboard_takes_it_off_the_list() {
            row.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Menu)
            verify(menu.opened)
            // The first entry takes focus: Enter picks it.
            tryVerify(() => {
                const focused = root.Window.activeFocusItem
                return focused !== null && focused.Accessible.role === Accessible.MenuItem
            })
            keyClick(Qt.Key_Return)
            verify(!menu.opened)
            compare(NotificationList.removeAppCalls, ["com.chat"])
        }

        function test_it_is_announced_by_its_name() {
            compare(row.Accessible.role, Accessible.ListItem)
            compare(row.Accessible.name, "Chat")
            verify(row.activeFocusOnTab)
        }
    }
}
