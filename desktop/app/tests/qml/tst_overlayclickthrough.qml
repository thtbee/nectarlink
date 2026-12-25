// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Window-level overlays (CommandPalette and DeviceMenu) must keep clicks and
// taps to themselves, matching Sheet (#1309): clicking a row, the card, or the
// scrim must never reach a Button or TapHandler on the page underneath.
Item {
    id: root
    width: 640
    height: 480

    property int pageButtonClicks: 0
    property int pageTaps: 0

    Item {
        anchors.fill: parent
        TapHandler { onTapped: root.pageTaps++ }
        Button {
            anchors.fill: parent
            text: "Page button"
            onClicked: root.pageButtonClicks++
        }
    }

    CommandPalette {
        id: palette
        visible: false
    }

    DeviceMenu {
        id: menu
        pinned: []
    }

    SignalSpy { id: pickedSpy; target: menu; signalName: "picked" }
    SignalSpy { id: pairSpy; target: menu; signalName: "pairRequested" }

    TestCase {
        name: "OverlayClickThrough"
        when: windowShown

        function init() {
            root.pageButtonClicks = 0
            root.pageTaps = 0
            palette.visible = false
            menu.close()
            AppController.closeCommandPaletteCalls = 0
            AppController.lastCommandPaletteRun = ""
            PaletteResults.setResults([
                { id: "open-settings", title: "Open Settings", subtitle: "Preferences" },
            ])
            DeviceList.clear()
            DeviceList.append({
                deviceId: "dev-a",
                name: "Phone A",
                kind: "phone",
                model: "",
                online: true,
            })
            DeviceList.revision++
            pickedSpy.clear()
            pairSpy.clear()
        }

        function cleanup() {
            palette.visible = false
            menu.close()
        }

        function pageUntouched(where) {
            compare(root.pageButtonClicks, 0, "page button stays unclicked (" + where + ")")
            compare(root.pageTaps, 0, "page tap handler stays untapped (" + where + ")")
        }

        function test_command_palette_clicks_stay_in_palette() {
            palette.visible = true
            waitForRendering(palette, 500)

            const row = findChild(palette, "commandPaletteRow_0")
            verify(row !== null)
            mouseClick(row)
            compare(AppController.lastCommandPaletteRun, "open-settings")
            pageUntouched("palette row")

            const card = findChild(palette, "commandPaletteCard")
            verify(card !== null)
            mouseClick(card, 8, 8, Qt.RightButton)
            pageUntouched("palette card right-click")

            mouseClick(root, 8, 8)
            compare(AppController.closeCommandPaletteCalls, 1)
            pageUntouched("palette scrim")

            palette.visible = false
            waitForRendering(root, 500)
            mouseClick(root, 8, 8)
            compare(root.pageButtonClicks, 1, "page works again once palette closes")
        }

        function test_device_menu_clicks_stay_in_menu() {
            menu.open()
            waitForRendering(menu, 500)

            const pairRow = findChild(menu, "deviceMenuPairRow")
            verify(pairRow !== null)
            mouseClick(pairRow)
            compare(pairSpy.count, 1)
            verify(!menu.opened)
            pageUntouched("device menu pair row")

            menu.open()
            waitForRendering(menu, 500)
            const card = findChild(menu, "deviceMenuCard")
            verify(card !== null)
            // The card's top-right padding: at (8, 8) the right-click lands on
            // the first device row and opens its pin menu instead.
            mouseClick(card, card.width - 3, 3, Qt.RightButton)
            pageUntouched("device menu card right-click")

            mouseClick(root, root.width - 8, 8)
            verify(!menu.opened)
            pageUntouched("device menu scrim")

            tryVerify(() => !menu.visible)
            mouseClick(root, root.width - 8, 8)
            compare(root.pageButtonClicks, 1, "page works again once device menu closes")
        }
    }
}
