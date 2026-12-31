// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// In a right-to-left language (Arabic) every window mirrors (#1251): the
// pieces that used to stay on the left, or run off the window's left edge,
// now sit on the right, in sight, with nothing squeezed to nothing.
Item {
    id: root
    width: 1100
    height: 800

    // Everything under test is made in here, mirrored as the windows are.
    Item {
        id: mirrored
        anchors.fill: parent
        LayoutMirroring.enabled: true
        LayoutMirroring.childrenInherit: true
    }

    Component {
        id: deviceComponent
        RailDevice { width: Theme.railWidth; name: "Pixel"; anchors.left: parent.left }
    }
    Component {
        id: starComponent
        StarPrompt {
            minuteMs: 10
            minutesOfUse: 3
            updatedWaitMs: 10
        }
    }
    Component {
        id: rowComponent
        ListRow {
            width: 500
            title: "Pure black (AMOLED)"
            description: "Pitch-black surfaces."
            iconPath: Icons.moon
            Toggle { label: "Pure black" }
        }
    }
    Component {
        id: foldComponent
        FoldHeader {
            width: 600
            iconPath: StrokeIcons.settingsCall
            title: "Calls"
            subtitle: "Answer and place calls on this PC"
            onToggled: open = !open
        }
    }
    Component {
        id: navComponent
        NavItem {
            width: Theme.railWidth
            iconPath: Icons.bell
            text: "Notifications"
            badge: 3
        }
    }
    Component {
        id: splitComponent
        HomeDeviceLayout {
            width: 700
            Rectangle { width: parent.width; height: 120 }
            player: Rectangle { width: 200; height: 120 }
        }
    }
    Component {
        id: homeComponent
        HomePage {
            anchors.fill: parent
            active: true
        }
    }
    Component {
        id: flickComponent
        Item {
            anchors.fill: parent
            property alias flick: flick
            property alias rail: rail
            Flickable {
                id: flick
                anchors.fill: parent
                contentHeight: 3000
            }
            ScrollRail {
                id: rail
                flick: flick
            }
        }
    }
    Component {
        id: settingsComponent
        SettingsPage {
            width: root.width
            height: root.height
            active: true
        }
    }

    Component { id: codeComponent; CodeDigits { code: "123456" } }
    Component { id: progressComponent; ProgressBar { width: 200; value: 0.25 } }
    Component {
        id: tilesComponent
        DeckTileGrid {
            width: 800
            page: Item {
                property var currentTiles: ["a", "b", "c", "d"].map((id) => ({ id: id, label: id, kind: "volume_up", icon: "" }))
                property var currentPage: ({ id: "main" })
                property var pagesList: [currentPage]
                property var tileStates: ({})
                property int draggedTileIndex: -1
                property int dropTargetIndex: -1
                property bool onMac: false
                function isTileHighlighted(kind, on) { return false }
                function canTest(tile) { return false }
                function iconPathFor(name, kind, on) { return Icons.deck }
                function choiceLabel(kind) { return kind }
                function openEditTile(tile) {}
                function openAddTile() {}
            }
        }
    }

    function find(item, name) {
        if (!item) return null
        if (item.objectName === name) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const hit = find(kids[i], name)
            if (hit) return hit
        }
        return null
    }

    // An item's left and right edges in the test window.
    function edges(item) {
        const p = item.mapToItem(root, 0, 0)
        return { left: p.x, right: p.x + item.width }
    }

    TestCase {
        function test_device_tip_opens_inside_the_window() {
            const device = createTemporaryObject(deviceComponent, mirrored)
            const tip = root.find(device.Window.contentItem, "railDeviceTip")
            verify(tip !== null)
            tip.reposition()
            verify(tip.width > 0 && tip.x >= 0)
            verify(tip.x + tip.width <= device.mapToItem(tip.parent, 0, 0).x)
        }

        name: "RightToLeft"
        when: windowShown

        function init() {
            Preferences.starPromptDone = false
            Preferences.starPromptUpdated = true
            Preferences.starPromptMinutes = 0
        }

        function test_the_star_prompt_unfolds_inside_the_window() {
            const prompt = createTemporaryObject(starComponent, mirrored, { eligible: true })
            tryCompare(prompt, "phase", "open")
            const star = root.find(prompt, "starButton")
            tryVerify(() => star.enabled, 5000)
            const pill = root.edges(root.find(prompt, "starPill"))
            const question = root.edges(root.find(prompt, "starQuestion"))
            // In the bottom left corner, where it was drawn off the edge (#1251).
            fuzzyCompare(pill.left, 20, 0.5)
            verify(question.left >= pill.left, JSON.stringify([question, pill]))
            verify(question.right <= pill.right, JSON.stringify([question, pill]))
            verify(root.edges(star).right <= pill.right)
        }

        // The code has to match the other device's, whatever its language.
        function test_the_pairing_code_reads_from_the_left() {
            const code = createTemporaryObject(codeComponent, mirrored)
            waitForRendering(code, 500)
            const tiles = []
            for (const child of code.children) {
                if (child.modelData !== undefined)
                    tiles.push(child)
            }
            tiles.sort((a, b) => a.mapToItem(root, 0, 0).x - b.mapToItem(root, 0, 0).x)
            compare(tiles.map((t) => t.modelData).join(""), "123456")
        }

        function test_a_progress_bar_fills_from_the_right() {
            const bar = createTemporaryObject(progressComponent, mirrored)
            const fill = root.find(bar, "progressFill")
            tryCompare(fill, "width", 50)
            fuzzyCompare(fill.x, 150, 0.5)
        }

        function test_a_deck_tile_lands_where_it_was_dropped() {
            const grid = createTemporaryObject(tilesComponent, mirrored)
            waitForRendering(grid, 500)
            const slots = []
            for (const child of grid.children) {
                if (child.modelData !== undefined)
                    slots.push(child)
            }
            verify(slots[0].x > slots[1].x, "the first tile is on the right")
            const from = slots[1].mapToItem(root, slots[1].width / 2, 70)
            const to = slots[0].mapToItem(root, slots[0].width / 2, 70)
            mousePress(root, from.x, from.y)
            for (let i = 1; i <= 8; i++)
                mouseMove(root, from.x + (to.x - from.x) * i / 8, from.y)
            compare(grid.page.draggedTileIndex, 1)
            compare(grid.page.dropTargetIndex, 0)
            DeckController.moves = []
            mouseRelease(root, to.x, to.y)
            compare(DeckController.moves, ["main|1|0"])
        }

        function test_a_settings_row_puts_its_control_on_the_left() {
            const row = createTemporaryObject(rowComponent, mirrored)
            waitForRendering(row, 500)
            const control = root.edges(root.find(row, "rowTrailing"))
            const texts = root.edges(root.find(row, "rowTexts"))
            verify(control.left < 20, JSON.stringify(control))
            verify(texts.left >= control.right, JSON.stringify([texts, control]))
            verify(texts.right <= row.width + 0.5, JSON.stringify(texts))
            verify(texts.right - texts.left > 100)

            // Stacked under the title, it lines up with the title's start: its right.
            row.stackBelow = true
            waitForRendering(row, 500)
            const under = root.edges(root.find(row, "rowTrailing"))
            const title = root.edges(root.find(row, "rowTexts"))
            fuzzyCompare(under.right, title.right, 0.5)
        }

        function test_a_settings_header_mirrors_and_opens_with_left() {
            const header = createTemporaryObject(foldComponent, mirrored)
            waitForRendering(header, 500)
            const chevron = root.edges(root.find(header, "foldChevron"))
            const texts = root.edges(root.find(header, "foldTexts"))
            const tile = root.edges(root.find(header, "foldTile"))
            fuzzyCompare(chevron.left, 12, 0.5)
            fuzzyCompare(tile.right, header.width - 12, 0.5)
            verify(texts.left >= chevron.right, JSON.stringify([texts, chevron]))
            verify(texts.right <= tile.left, JSON.stringify([texts, tile]))
            verify(texts.right - texts.left > 200)

            header.forceActiveFocus()
            keyClick(Qt.Key_Right)
            verify(!header.open)
            keyClick(Qt.Key_Left)
            verify(header.open)
            keyClick(Qt.Key_Right)
            verify(!header.open)
        }

        function test_a_rail_badge_sits_on_the_icons_left() {
            const nav = createTemporaryObject(navComponent, mirrored)
            waitForRendering(nav, 500)
            const badge = root.find(nav, "navBadge")
            verify(badge.visible)
            verify(badge.x + badge.width / 2 < nav.width / 2, badge.x)
        }

        function test_the_device_card_puts_the_phone_info_on_the_right() {
            const split = createTemporaryObject(splitComponent, mirrored)
            waitForRendering(split, 500)
            verify(split.sideBySide)
            const info = root.edges(root.find(split, "deviceInfo"))
            const divider = root.edges(root.find(split, "deviceDivider"))
            const player = root.edges(root.find(split, "devicePlayer"))
            fuzzyCompare(info.right, split.width, 0.5)
            fuzzyCompare(player.left, 0, 0.5)
            verify(divider.right <= info.left, JSON.stringify([divider, info]))
            verify(divider.left >= player.right, JSON.stringify([divider, player]))
        }

        function test_the_phone_card_reads_from_the_right() {
            DeviceList.clear()
            DeviceList.append({
                deviceId: "phone-1", name: "Pixel 9", rawName: "Pixel 9", hasNickname: false,
                kind: "phone", os: "android", osVersion: "15", model: "Pixel 9", online: true,
                path: "lan", rttMs: 12, battery: 80, charging: false, batteryPlugged: "",
                batteryFullIn: -1, batteryUnplugAt: 0, batteryPlugInAt: 0, cellBars: -1, cellType: "", wifiBars: 3, power: "assist",
                lastSeen: 0, pairedAt: 0, accent: "", screen: "", reconnect: true,
                proximity: "", proximityReason: "", removedByPeer: false, notifyHeldAway: false, awayNotify: true,
                awayControl: true, proximityLevel: "room", proximityRssi: -999
            })
            DeviceList.revision += 1
            try {
                const page = createTemporaryObject(homeComponent, mirrored)
                tryVerify(() => root.find(page, "deviceInfo") !== null)
                waitForRendering(page, 500)
                const name = root.find(page, "deviceName")
                compare(name.effectiveHorizontalAlignment, Text.AlignRight)
                const info = root.edges(root.find(page, "deviceInfo"))
                const words = root.edges(name)
                verify(words.right <= info.right - 60, "left of the phone's picture: " + JSON.stringify([words, info]))
                const player = root.edges(root.find(page, "devicePlayer"))
                verify(player.right < info.left, "Now playing on the left")
                // Small: the name beside its icon on the right, the actions on the left.
                page.arrange.setSize("device", "s")
                waitForRendering(page, 500)
                const row = root.edges(root.find(page, "deviceRow"))
                const text = root.edges(root.find(page, "deviceRowText"))
                const actions = root.edges(root.find(page, "deviceRowActions"))
                fuzzyCompare(text.right, row.right - 52, 1)
                fuzzyCompare(actions.left, row.left, 1)
                verify(actions.right < text.left)
            } finally {
                Preferences.resetHomeStub()
                DeviceList.clear()
                DeviceList.revision += 1
            }
        }

        function test_the_scroll_bar_is_on_the_left() {
            const holder = createTemporaryObject(flickComponent, mirrored)
            waitForRendering(holder, 500)
            verify(holder.rail.visible)
            verify(holder.rail.x < 20, holder.rail.x)
        }

        function test_settings_has_its_sidebar_on_the_right() {
            const page = createTemporaryObject(settingsComponent, mirrored)
            tryVerify(() => page.ready === undefined || page.ready, 5000)
            waitForRendering(page, 500)
            verify(!page.onePage)
            const sidebar = root.edges(root.find(page, "settingsSidebar"))
            const content = root.edges(root.find(page, "settingsContent"))
            fuzzyCompare(sidebar.right, root.width - Theme.contentPadding, 0.5)
            fuzzyCompare(content.left, 0, 0.5)
            verify(content.right <= sidebar.left - 16, JSON.stringify([content, sidebar]))
            verify(content.right - content.left > 400, JSON.stringify(content))
        }
    }
}
