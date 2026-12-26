// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Window overlays (Sheet, CommandPalette, AgentConfirmSheet, WhatsNewPanel,
// DeviceMenu) and page-level Esc shortcuts / ContextMenus must never compete
// with Qt.WindowShortcut ambiguity when both are active in the same window.
Item {
    id: root
    width: 640
    height: 480

    property int pageEscapes: 0

    Button { id: anchorButton; text: "Anchor" }

    Shortcut {
        sequence: "Esc"
        enabled: !pageMenu.opened && !ModalStack.top(root.Window.window)
        onActivated: root.pageEscapes++
    }

    ContextMenu { id: pageMenu }

    Sheet {
        id: topSheet
        Button { text: "Close" }
    }

    AgentConfirmSheet { id: agentSheet }

    WhatsNewPanel {
        id: whatsNew
        anchorItem: anchorButton
    }

    DeviceMenu {
        id: deviceMenu
        pinned: []
    }

    RailDeviceStack {
        id: railStack
        width: Theme.railWidth
        height: 200
        pinnedIds: ["dev-a"]
        currentIndex: 0
    }

    Loader {
        id: palette
        anchors.fill: parent
        active: false
        sourceComponent: CommandPalette {}
    }

    TestCase {
        name: "EscapeShortcuts"
        when: windowShown

        function init() {
            root.pageEscapes = 0
            pageMenu.close()
            topSheet.close()
            whatsNew.close()
            deviceMenu.close()
            const railMenu = findChild(root.Window.contentItem, "railMenu")
            if (railMenu) railMenu.close()
            palette.active = false
            Agents.confirmation = ""
            Agents.answers = []
            AppController.closeCommandPaletteCalls = 0
            DeviceList.clear()
            DeviceList.append({
                deviceId: "dev-a",
                name: "Phone A",
                kind: "phone",
                model: "",
                online: true,
            })
            DeviceList.revision++
        }

        function cleanup() {
            palette.active = false
            topSheet.close()
            whatsNew.close()
            deviceMenu.close()
            const railMenu = findChild(root.Window.contentItem, "railMenu")
            if (railMenu) railMenu.close()
            pageMenu.close()
            Agents.confirmation = ""
            Agents.answers = []
        }

        function test_overlays_take_escape_without_ambiguity_over_page_and_context_menu() {
            pageMenu.openAt(anchorButton, 10, 10, [{ key: "a", label: "Action", icon: Icons.copy }])
            verify(pageMenu.opened)

            palette.active = true
            tryVerify(() => palette.item !== null && palette.item.topmost)
            keyClick(Qt.Key_Escape)
            compare(AppController.closeCommandPaletteCalls, 1)
            verify(pageMenu.opened, "page context menu stays open behind palette")
            compare(root.pageEscapes, 0)
            palette.active = false

            topSheet.open()
            verify(topSheet.topmost)
            keyClick(Qt.Key_Escape)
            verify(!topSheet.opened)
            verify(pageMenu.opened)
            compare(root.pageEscapes, 0)

            whatsNew.open()
            verify(whatsNew.topmost)
            keyClick(Qt.Key_Escape)
            verify(!whatsNew.opened)
            verify(pageMenu.opened)
            compare(root.pageEscapes, 0)

            deviceMenu.open()
            verify(deviceMenu.topmost)
            keyClick(Qt.Key_Escape)
            verify(!deviceMenu.opened)
            verify(pageMenu.opened)
            compare(root.pageEscapes, 0)

            // With all window overlays closed, Esc closes the page ContextMenu first, then reaches the page.
            keyClick(Qt.Key_Escape)
            verify(!pageMenu.opened)
            compare(root.pageEscapes, 0)

            keyClick(Qt.Key_Escape)
            compare(root.pageEscapes, 1)
        }

        function test_sheet_over_agent_confirm_sheet_dismisses_in_stack_order() {
            Agents.confirmation = JSON.stringify({
                id: "req-1",
                client: "Test Agent",
                action: "sms.send",
                title: "Send a text message",
                device: "Phone A",
                details: [],
                canRemember: false,
            })
            verify(agentSheet.opened && agentSheet.topmost)

            topSheet.open()
            verify(topSheet.topmost && !agentSheet.topmost)

            keyClick(Qt.Key_Escape)
            verify(!topSheet.opened, "covering sheet closes first")
            verify(agentSheet.opened && agentSheet.topmost, "agent prompt stays open underneath")
            compare(Agents.answers.length, 0)

            keyClick(Qt.Key_Escape)
            compare(Agents.answers.length, 1)
            compare(Agents.answers[0][0], "req-1")
            compare(Agents.answers[0][1], "deny")
            verify(!agentSheet.opened)
            compare(root.pageEscapes, 0)
        }

        function test_device_menu_row_menu_and_covered_by_sheet() {
            deviceMenu.open()
            waitForRendering(deviceMenu, 500)
            const rowMenu = findChild(deviceMenu, "deviceRowMenu")
            verify(rowMenu !== null)
            deviceMenu.openRowMenu(anchorButton, 10, 10, "dev-a", false)
            verify(rowMenu.opened)

            // First Esc closes the inner rowMenu while keeping DeviceMenu open.
            keyClick(Qt.Key_Escape)
            verify(!rowMenu.opened, "rowMenu closes on first Escape")
            verify(deviceMenu.opened && deviceMenu.topmost)
            compare(root.pageEscapes, 0)

            // Re-open rowMenu, then open a Sheet over DeviceMenu: DeviceMenu and rowMenu both close.
            deviceMenu.openRowMenu(anchorButton, 10, 10, "dev-a", false)
            verify(rowMenu.opened)
            topSheet.open()
            verify(!deviceMenu.opened)
            verify(!rowMenu.opened, "rowMenu closes when DeviceMenu is covered by a sheet")
            verify(topSheet.topmost)

            keyClick(Qt.Key_Escape)
            verify(!topSheet.opened)
            compare(root.pageEscapes, 0)
        }

        function test_whats_new_closes_when_covered_by_sheet_and_mouse_close_drops_focus() {
            anchorButton.forceActiveFocus(Qt.TabFocusReason)
            whatsNew.open()
            verify(whatsNew.opened && whatsNew.topmost)
            whatsNew.close()
            verify(!whatsNew.opened)
            verify(!anchorButton.activeFocus, "mouse close does not restore focus to anchor")

            whatsNew.open()
            verify(whatsNew.opened && whatsNew.topmost)
            topSheet.open()
            verify(!whatsNew.opened)
            verify(topSheet.topmost)
            keyClick(Qt.Key_Escape)
            verify(!topSheet.opened)
            compare(root.pageEscapes, 0)
        }

        function test_rail_menu_takes_escape_over_page_and_closes_when_covered() {
            waitForRendering(railStack, 500)
            const railMenu = findChild(root.Window.contentItem, "railMenu")
            verify(railMenu !== null)

            pageMenu.openAt(anchorButton, 10, 10, [{ key: "a", label: "Action", icon: Icons.copy }])
            verify(pageMenu.opened)

            railStack.openMenu(anchorButton, 10, 10, "dev-a", false)
            verify(railMenu.opened)
            verify(ModalStack.top(root.Window.window) !== null)

            // Esc closes the rail ContextMenu first without ambiguity with pageMenu or the page.
            keyClick(Qt.Key_Escape)
            verify(!railMenu.opened)
            verify(ModalStack.top(root.Window.window) === null)
            verify(pageMenu.opened)
            compare(root.pageEscapes, 0)

            keyClick(Qt.Key_Escape)
            verify(!pageMenu.opened)
            compare(root.pageEscapes, 0)

            keyClick(Qt.Key_Escape)
            compare(root.pageEscapes, 1)

            // Opening a Sheet over the rail menu closes the rail menu.
            railStack.openMenu(anchorButton, 10, 10, "dev-a", false)
            verify(railMenu.opened)
            topSheet.open()
            verify(!railMenu.opened, "railMenu closes when covered by a sheet")
            verify(topSheet.topmost)
            keyClick(Qt.Key_Escape)
            verify(!topSheet.opened)
            compare(root.pageEscapes, 1)
        }
    }
}
