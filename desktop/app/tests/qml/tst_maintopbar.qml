// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The main window's title bar: one line, 48 high, with the devices after the
// page's title. When it's tight, Commands loses its text, then the devices
// fold, then the title elides, and nothing overlaps on the way.
Item {
    id: root
    width: 1100
    height: 300

    // What's left of the smallest window beside the rail and the window's buttons.
    readonly property int smallest: Theme.layout.minWindow[0] - Theme.railWidth - 3 * 46

    NativeWindow { id: fake }
    Item {
        id: somePage
        property bool canCustomize: true
        property bool editing: false
        property bool canClearChat: true
    }

    Item {
        id: side
        anchors.fill: parent
        LayoutMirroring.childrenInherit: true
        MainTopBar {
            id: bar
            window: fake
            width: root.width
        }
        CaptionButtons {
            id: captionButtons
            window: fake
            y: 100
        }
        NavRail {
            id: rail
            y: 100
            height: 200
        }
    }

    SignalSpy { id: pickedSpy; target: bar; signalName: "devicePicked" }
    SignalSpy { id: allSpy; target: bar; signalName: "allDevicesPicked" }
    SignalSpy { id: moreSpy; target: bar; signalName: "moreDevicesRequested" }

    function find(item, name) {
        if (item.objectName === name)
            return item
        for (const child of item.children || []) {
            const hit = find(child, name)
            if (hit)
                return hit
        }
        return null
    }

    // What shows in the bar, from the leading edge.
    function pieces() {
        const names = ["backToHome", "pageTitle", "deviceBarAllChip"]
        for (let i = 0; i < DeviceList.count; i++)
            names.push("deviceBarChip_" + i)
        const list = names.concat(["deviceBarMoreChip", "sharingPill"]).map(name => find(bar, name))
        return list.concat(Array.from(find(bar, "topBarActions").children)).filter(item => item && item.visible && item.width > 0)
    }
    // What's wrong with how they lie: "" when nothing is.
    function problem() {
        let end = 0
        for (const item of pieces()) {
            const at = item.mapToItem(bar, 0, 0)
            const start = side.LayoutMirroring.enabled ? bar.width - at.x - item.width : at.x
            const name = (item.objectName || item.text) + " at " + start
            if (start < end - 0.5)
                return name + " starts before " + end
            if (at.y < 0 || at.y + item.height > bar.height)
                return name + " is taller than the bar"
            end = start + item.width
        }
        return end > bar.width + 0.5 ? "it ends at " + end + " of " + bar.width : ""
    }

    TestCase {
        name: "MainTopBar"
        when: windowShown

        function init() {
            fake.page = "home"
            fake.currentPage = somePage
            fake.currentDeviceName = "Pixel 9"
            root.width = 1100
            side.LayoutMirroring.enabled = false
            bar.currentDevice = 0
            bar.deviceFilter = ""
            setDevices([])
            pickedSpy.clear()
            allSpy.clear()
            moreSpy.clear()
        }
        function cleanup() {
            Preferences.textSize = 100
            Preferences.theme = "bloom"
            Prompts.pcMirrorActive = false
            Prompts.pcMirrorDeviceName = ""
            TransferList.waitingCount = 0
            Updater.canUpdate = false
            Updater.updateVersion = ""
            Updater.updateBusy = false
            Updater.updateProgress = 0
            setDevices([])
        }

        function setDevices(names) {
            DeviceList.clear()
            names.forEach((name, i) => DeviceList.append({ deviceId: "dev-" + i, name: name, kind: "phone", online: true }))
            DeviceList.revision++
        }
        function five() {
            setDevices(["Samsung Galaxy S26 Ultra from the office", "Pixel 9 Pro XL", "Work Phone", "Desk PC", "Xiaomi Pad 8 Pro"])
        }
        function settled(what) {
            // The rows lay themselves out with the next frame.
            wait(20)
            tryVerify(() => root.problem() === "", 1000, what + ": " + root.problem())
        }

        // The desktop's title bar has buttons of its own (#1847): ours make room.
        function test_the_systems_title_bar_takes_the_buttons() {
            const shown = Qt.platform.os !== "osx"
            compare(captionButtons.visible, shown)
            fake.systemTitleBar = true
            verify(!captionButtons.visible)
            compare(captionButtons.width, 0)
            fake.systemTitleBar = false
            compare(captionButtons.visible, shown)
        }

        function test_its_height_and_the_buttons() {
            setDevices(["Pixel 9", "Desk PC"])
            compare(Theme.topBarHeight, 48)
            compare(bar.height, 48)
            compare(captionButtons.height, 48)
            if (captionButtons.visible)
                fuzzyCompare(captionButtons.width, 3 * 46, 1.5)
            compare(root.find(bar, "pageTitle").font.pixelSize, 17)
            compare(root.find(bar, "deviceBarChip_0").height, 28)
            for (const button of root.find(bar, "topBarActions").children) {
                if (button.visible)
                    compare(button.height, 32, button.label)
            }
            // The rail's logo is on the same line.
            const mark = rail.children[0]
            compare(mark.width, 32)
            compare(mark.y + mark.height / 2, bar.height / 2)
            settled("wide")
        }

        function test_the_devices_are_in_the_bar_data() {
            return ["home", "notifications", "messages", "calls", "photos", "apps", "adb"].map(page => ({ tag: page, page: page, there: true }))
                .concat(["settings", "deck", "guide", "timeline", "chat"].map(page => ({ tag: page, page: page, there: false })))
        }
        function test_the_devices_are_in_the_bar(data) {
            setDevices(["Pixel 9", "Desk PC"])
            fake.page = data.page
            const chip = root.find(bar, "deviceBarChip_1")
            compare(chip.visible, data.there)
            compare(root.find(bar, "deviceBarAllChip").visible, data.page === "notifications")
            settled(data.page)
            if (!data.there)
                return
            mouseClick(chip)
            compare(pickedSpy.count, 1)
            compare(pickedSpy.signalArguments[0][0], 1)
            compare(pickedSpy.signalArguments[0][1], "dev-1")
            if (data.page === "notifications") {
                mouseClick(root.find(bar, "deviceBarAllChip"))
                compare(allSpy.count, 1)
            }
            setDevices(["Pixel 9"])
            verify(!root.find(bar, "devicePillBar").visible, "one device: nothing to pick")
        }

        // The smallest window with a phone and a PC: the red pill had only "Stop".
        function test_the_sharing_pill_says_what_it_is() {
            setDevices(["Testphone", "instabox-kde"])
            Prompts.pcMirrorDeviceName = "instabox-kde"
            Prompts.pcMirrorActive = true
            const label = root.find(bar, "sharingLabel")
            const title = root.find(bar, "pageTitle")
            for (let width = 1600; width >= root.smallest; width -= 25) {
                root.width = width
                verify(label.visible && !label.truncated, width + ": " + label.text)
                compare(title.width, bar.titleWidth, width + ": the title is whole")
            }
            compare(label.text, "Sharing screen")
            settled("smallest")
        }

        function test_what_gives_way_first() {
            five()
            const commands = root.find(bar, "commandsButton")
            const title = root.find(bar, "pageTitle")
            const devices = root.find(bar, "devicePillBar")
            let noText = false
            let folded = false
            root.width = 1600
            verify(commands.hasText)
            for (let width = 1600; width >= root.smallest; width -= 25) {
                root.width = width
                if (commands.hasText)
                    compare(devices.implicitWidth, devices.naturalWidth, width + ": Commands goes first")
                if (title.width < bar.titleWidth)
                    compare(devices.implicitWidth, devices.leastWidth, width + ": the title goes last")
                noText = noText || !commands.hasText
                folded = folded || devices.folded.hidden > 0
                settled(width)
            }
            verify(noText)
            verify(folded)
            compare(commands.Accessible.name, "Commands", "it's still called that")
        }

        function test_the_smallest_window_with_everything_in_it_data() {
            const rows = []
            for (const theme of ["bloom", "graphite", "fluent", "glass", "hive"])
                for (const page of ["home", "notifications", "chat"])
                    for (const rtl of [false, true])
                        rows.push({ tag: theme + " " + page + (rtl ? " mirrored" : ""), theme: theme, page: page, rtl: rtl })
            return rows
        }
        function test_the_smallest_window_with_everything_in_it(data) {
            five()
            Preferences.theme = data.theme
            Preferences.textSize = 125
            fake.page = data.page
            fake.currentDeviceName = "Samsung Galaxy S26 Ultra from the office"
            Prompts.pcMirrorDeviceName = "Samsung Galaxy S26 Ultra"
            Prompts.pcMirrorActive = true
            TransferList.waitingCount = 3
            Updater.canUpdate = true
            Updater.updateVersion = "Nightly 12 (Amber Clover)"
            side.LayoutMirroring.enabled = data.rtl
            root.width = root.smallest
            settled(data.tag)
            const title = root.find(bar, "pageTitle")
            verify(title.width >= Math.min(60, bar.titleWidth), "the title still says something: " + title.width)
            compare(root.find(bar, "deviceBarMoreChip").visible, data.page !== "chat")
            compare(root.find(bar, "clearChat").visible, data.page === "chat")
            verify(root.find(bar, "updateButton").visible && root.find(bar, "updateButton").hasText)
        }

        function test_the_rest_of_the_devices_are_a_menu_away() {
            five()
            root.width = root.smallest
            settled("smallest")
            const more = root.find(bar, "deviceBarMoreChip")
            mouseClick(more)
            compare(moreSpy.count, 1)
            verify(moreSpy.signalArguments[0][0] === more)
            bar.pickDevice(moreSpy.signalArguments[0][1][0].key)
            compare(pickedSpy.count, 1)
        }

        function test_update_while_a_new_version_waits() {
            const update = root.find(bar, "updateButton")
            const progress = root.find(update, "updateProgress")
            verify(!update.visible)
            Updater.updateVersion = "0.1.9"
            verify(!update.visible, "this copy doesn't update itself")
            Updater.canUpdate = true
            verify(update.visible)
            verify(update.filled)
            compare(update.height, 32)
            compare(update.text, "Update")
            compare(update.effectiveTip, "Update to 0.1.9")
            settled("with Update")
            verify(root.find(bar, "topBarActions").children[0] === update, "it's the first")

            const before = Updater.installUpdateCalls
            mouseClick(update)
            compare(Updater.installUpdateCalls, before + 1)

            // It downloads: how far, in the button, which stays as wide.
            const width = update.width
            Updater.updateBusy = true
            Updater.updateProgress = -1
            verify(progress.visible && progress.indeterminate)
            Updater.updateProgress = 0.4
            verify(!progress.indeterminate)
            compare(progress.value, 0.4)
            compare(update.width, width)
            verify(progress.width > 0 && progress.width < width)
            compare(update.opacity, 1)
            mouseClick(update)
            update.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Return)
            compare(Updater.installUpdateCalls, before + 1, "not twice")

            // It failed: the button is back.
            Updater.updateBusy = false
            Updater.updateProgress = -1
            verify(!progress.visible)
            keyClick(Qt.Key_Return)
            compare(Updater.installUpdateCalls, before + 2)

            Updater.updateVersion = ""
            verify(!update.visible)
        }

        function test_no_button_drags_the_window() {
            for (const button of root.find(bar, "topBarActions").children)
                verify(fake.holes.indexOf(button) >= 0, button.label)
            verify(fake.holes.indexOf(root.find(bar, "backToHome")) >= 0)
        }

        function test_an_icon_says_its_name() {
            const timeline = root.find(bar, "timelineButton")
            verify(!timeline.hasText)
            compare(timeline.effectiveTip, "Timeline")
            compare(timeline.Accessible.name, "Timeline")
            compare(root.find(bar, "whatsNewButton").Accessible.name, "What's new")
            compare(root.find(bar, "syncButton").Accessible.name, "Refresh")
        }
    }
}
