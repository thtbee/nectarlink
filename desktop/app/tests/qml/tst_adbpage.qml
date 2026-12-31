// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// The adb page (#1733, #1804): a command runs on the phone chosen and goes on when the page
// is left, it says how long and how far it is, its output follows in order and within bounds, and what's typed reads left to
// right in every language.
Item {
    id: root
    width: 1000
    height: 700

    Item {
        id: holder
        anchors.fill: parent
        property bool rtl: false
        LayoutMirroring.enabled: rtl
        LayoutMirroring.childrenInherit: true
    }

    Component {
        id: pageComponent
        AdbPage {
            anchors.fill: parent
            deviceId: "phone-1"
            deviceName: "Pixel"
        }
    }
    SignalSpy { id: linkSpy; signalName: "showMeRequested" }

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

    TestCase {
        name: "AdbPage"
        when: windowShown

        property var page: null
        function at(name) { return root.find(page, name) }
        // As a person clicks: on what a frame has shown. Until the first one, the column
        // round the buttons has no height, and a click on them reaches nothing.
        function click(name) {
            verify(waitForPolish(root.Window.window))
            mouseClick(at(name))
        }

        // Long enough after a command began or ended for a click not to be the second of two.
        function settle() { page.turnedAt = 0 }

        function init() {
            AdbCommands.reset()
            AdbCommands.enabled = true
            root.width = 1000
            root.height = 700
            holder.rtl = false
            page = createTemporaryObject(pageComponent, holder, { active: true })
            verify(page)
            linkSpy.target = page
            linkSpy.clear()
            tryCompare(at("adbCommand"), "activeFocus", true)
        }
        function cleanup() {
            if (page)
                page.active = false
            page = null
        }

        function type(text) {
            at("adbCommand").text = ""
            for (const c of text)
                keyClick(c)
        }

        function test_enter_runs_what_was_typed_on_the_phone_chosen() {
            compare(AdbCommands.watched, "phone-1")
            type("shell id  -u ")
            keyClick(Qt.Key_Return)
            compare(AdbCommands.ran, [["phone-1", "shell id  -u "]])
            compare(at("adbRun").text, "Stop")
            compare(at("adbProgress").text, "Running…")
            // One at a time: Enter does nothing now.
            keyClick(Qt.Key_Return)
            compare(AdbCommands.ran.length, 1)
        }

        function test_run_and_stop_are_one_button() {
            verify(!at("adbRun").enabled, "nothing typed")
            at("adbCommand").text = "logcat"
            click("adbRun")
            compare(AdbCommands.ran.length, 1)
            settle()
            click("adbRun")
            compare(AdbCommands.stopped, ["phone-1"])
            compare(at("adbProgress").text, "Stopped")
            compare(at("adbRun").text, "Run")
        }

        function test_a_double_click_on_run_runs_once() {
            at("adbCommand").text = "logcat"
            click("adbRun")
            click("adbRun")
            compare(AdbCommands.ran.length, 1)
            compare(AdbCommands.stopped, [], "the second click doesn't stop it")
            // Nor on Stop, whose command has ended by the second click.
            settle()
            click("adbRun")
            click("adbRun")
            compare(AdbCommands.stopped, ["phone-1"])
            compare(AdbCommands.ran.length, 1)
            // A saved one that ends at once.
            AdbCommands.saved = JSON.stringify([{ id: "adb-1", name: "Model", command: "shell getprop" }])
            settle()
            click("adbSavedRun:adb-1")
            AdbCommands.show({ ended: { kind: "exit", code: 0 } })
            click("adbSavedRun:adb-1")
            compare(AdbCommands.ran.length, 2)
        }

        function test_a_list_is_made_run_and_changed() {
            click("adbNewList")
            tryVerify(() => sheetPart("adbListName") !== null)
            tryCompare(sheetPart("adbListName"), "activeFocus", true)
            verify(!sheetPart("adbListSave").enabled, "nothing in it")
            sheetPart("adbListName").text = "Get in"
            sheetPart("adbListLines").text = "root\n\nremount\nshell id"
            AdbCommands.refusal = "Line 3: no."
            sheetPart("adbListSave").clicked()
            compare(sheetPart("adbListProblem").text, "Line 3: no.")
            verify(sheet().opened)
            AdbCommands.refusal = ""
            sheetPart("adbListSave").clicked()
            verify(!sheet().opened)
            const list = { id: "adb-1", name: "Get in", command: "", commands: ["root", "remount", "shell id"] }
            compare(JSON.parse(AdbCommands.saved), [list])

            tryVerify(() => !sheet().visible)
            click("adbSavedRun:adb-1")
            compare(AdbCommands.ran, [["phone-1", list.commands]])
            compare(at("adbProgress").text, "Command 1 of 3 · Running…")
            AdbCommands.show({ at: 2, of: 3, ended: { kind: "exit", code: 1 } })
            compare(at("adbProgress").text, "Command 2 of 3 · Ended with exit code 1")
            compare(at("adbProgress").color, Theme.error)

            at("adbSavedEdit:adb-1").clicked()
            compare(sheetPart("adbListLines").text, "root\nremount\nshell id")
            compare(sheetPart("adbListName").text, "Get in")
            sheetPart("adbListLines").text = "shell id"
            sheetPart("adbListSave").clicked()
            compare(JSON.parse(AdbCommands.saved), [{ id: "adb-1", name: "Get in", command: "shell id" }])
        }
        // The sheet moves up to the window's own layer when that has one.
        function sheet() { return findChild(page, "adbListSheet") || root.find(root.Window.window.contentItem, "adbListSheet") }
        function sheetPart(name) { return sheet() ? findChild(sheet(), name) : null }

        function test_names_the_phone_wont_take_are_asked_about_first() {
            const names = at("adbNames")
            verify(!names.visible)
            AdbCommands.show({ ended: { kind: "names", names: ["a:b.mkv", "why?.txt"], count: 7 } })
            verify(names.visible)
            compare(at("adbNamesList").text, "a:b.mkv\nwhy?.txt\nand 5 more")
            compare(at("adbProgress").text, "Nothing was copied yet.")
            compare(at("adbProgress").color, Theme.surfaceContentVariant)
            click("adbNamesAnyway")
            compare(AdbCommands.anyways, 0, "not by the second click on Run")
            tryCompare(at("adbNamesAnyway"), "arming", false)
            click("adbNamesAnyway")
            compare(AdbCommands.anyways, 1)
            verify(!names.visible)
            AdbCommands.show({ ended: { kind: "names", names: ["a:b.mkv"], count: 1 } })
            compare(at("adbNamesList").text, "a:b.mkv")
            click("adbNamesCancel")
            verify(!names.visible)
        }

        function test_what_isnt_connected_is_named_and_can_be_connected() {
            const parts = at("adbParts")
            verify(!parts.visible && !at("adbConnectPanel").visible)
            const status = { kind: "todo", text: "In Pixel's Developer options…", action: "connect" }
            const reach = (more) => Object.assign({ linked: true, wireless: false, both: false, connecting: false, problem: "" }, more)
            AdbCommands.show({ status: status, reach: reach({}) })
            compare(parts.text, "NectarLink: connected · adb: not connected")
            verify(!at("adbLinkAction").visible)
            AdbCommands.show({ status: status, reach: reach({ linked: false }) })
            compare(parts.text, "NectarLink: not connected · adb: not connected")
            const before = AppController.syncNowCalls
            click("adbLinkAction")
            compare(AppController.syncNowCalls, before + 1)

            // One click tries, and shows what else there is.
            click("adbStatusAction")
            compare(AdbCommands.connects, [["phone-1", ""]])
            verify(at("adbConnectPanel").visible && !at("adbStatusAction").visible)
            tryCompare(at("adbPairingCode"), "activeFocus", true)
            AdbCommands.show({ status: status, reach: reach({ connecting: true }) })
            verify(at("adbConnect").busy)
            keyClick("1")
            keyClick(Qt.Key_Return)
            compare(AdbCommands.pairs, [], "one at a time")
            AdbCommands.show({ status: status, reach: reach({ problem: "adb still doesn't reach Pixel." }) })
            compare(at("adbConnectProblem").text, "adb still doesn't reach Pixel.")

            at("adbPairingCode").text = "123456"
            at("adbAddress").text = "192.168.1.20:41001"
            click("adbPair")
            compare(AdbCommands.pairs, [["phone-1", "123456", "192.168.1.20:41001"]])
            compare(at("adbPairingCode").text + at("adbAddress").text, "", "a code works once")
            AdbCommands.refusal = "The pairing code has 6 digits."
            at("adbPairingCode").text = "12"
            click("adbPair")
            compare(at("adbConnectProblem").text, "The pairing code has 6 digits.")
            compare(at("adbPairingCode").text, "12")
            AdbCommands.refusal = ""

            AdbCommands.show({})
            verify(!at("adbConnectPanel").visible, "it's there")
            verify(!parts.visible)
        }

        function test_a_cable_and_wifi_at_once_can_be_picked_from() {
            verify(!at("adbWay").visible)
            AdbCommands.show({ reach: { linked: true, wireless: false, both: true, connecting: false, problem: "" } })
            verify(at("adbWay").visible)
            compare(at("adbWay").value, "usb")
            at("adbWay").picked("wifi")
            compare(AdbCommands.ways, [["phone-1", true]])
        }

        function test_a_refused_command_says_why_until_its_changed() {
            AdbCommands.refusal = "kill-server isn't run here."
            at("adbCommand").text = "kill-server"
            click("adbRun")
            compare(at("adbProblem").text, "kill-server isn't run here.")
            verify(at("adbProblem").visible)
            compare(AdbCommands.ran.length, 0)
            at("adbCommand").forceActiveFocus()
            keyClick("x")
            verify(!at("adbProblem").visible)
        }

        function test_output_follows_as_plain_text_and_drops_its_start() {
            const output = at("adbOutput")
            AdbCommands.run("phone-1", "logcat")
            AdbCommands.write("one <b>two</b>\n")
            tryCompare(output, "text", "one <b>two</b>\n")
            AdbCommands.write("three 🙂\n")
            tryCompare(output, "text", "one <b>two</b>\nthree 🙂\n")
            AdbCommands.forget(15)
            AdbCommands.write("four\n")
            tryCompare(output, "text", "three 🙂\nfour\n")
            compare(output.textFormat, TextEdit.PlainText)
            verify(output.readOnly)

            // What came last shows, though the timer is off by then.
            AdbCommands.write("last")
            AdbCommands.show({ ended: { kind: "exit", code: 0 } })
            compare(output.text, "three 🙂\nfour\nlast")
            compare(at("adbProgress").text, "Ended with exit code 0")
            verify(at("adbCut").visible)
        }

        function test_a_command_that_ended_at_once_shows_its_own_output() {
            const output = at("adbOutput")
            const exit = { kind: "exit", code: 0 }
            AdbCommands.run("phone-1", "shell id")
            AdbCommands.write("uid=2000\n")
            AdbCommands.show({ ended: exit })
            compare(output.text, "uid=2000\n")
            // The same result twice more, never seen running.
            AdbCommands.runAtOnce("Pixel\n", exit)
            compare(output.text, "Pixel\n")
            AdbCommands.runAtOnce("Pixel 9\n", exit)
            compare(output.text, "Pixel 9\n")
            // One that didn't run leaves nothing of the last one's.
            AdbCommands.runAtOnce("", { kind: "failed", text: "NectarLink isn't using adb." })
            compare(output.text, "")
            compare(at("adbProgress").text, "NectarLink isn't using adb.")
        }

        function test_the_end_stays_in_sight_unless_someone_reads_further_up() {
            const view = at("adbOutputView")
            AdbCommands.run("phone-1", "logcat")
            let lines = ""
            for (let i = 0; i < 200; i++)
                lines += "line " + i + "\n"
            AdbCommands.write(lines)
            tryVerify(() => view.contentHeight > view.height * 2)
            tryVerify(() => view.contentY > 0 && view.contentY >= view.contentHeight - view.height - 8)
            view.contentY = 40
            AdbCommands.write("more\n")
            tryVerify(() => at("adbOutput").text.endsWith("more\n"))
            wait(50)
            compare(view.contentY, 40)

            // Another command starts over, in sight.
            AdbCommands.run("phone-1", "shell id")
            AdbCommands.write("uid=2000\n")
            tryCompare(at("adbOutput"), "text", "uid=2000\n")
            compare(view.contentY, 0)
        }

        function test_the_end_shows_on_opening_and_when_the_room_shrinks() {
            const view = at("adbOutputView")
            const atEnd = () => view.contentHeight > view.height
                && Math.abs(view.contentY - (view.contentHeight - view.height)) < 1
            page.active = false
            let lines = ""
            for (let i = 0; i < 200; i++)
                lines += "line " + i + "\n"
            AdbCommands.write(lines)
            page.active = true
            tryVerify(atEnd)
            // A smaller window, then the note that takes a line.
            root.height = 600
            tryVerify(atEnd)
            AdbCommands.forget(7)
            AdbCommands.show({ running: true, started: true })
            tryCompare(at("adbCut"), "visible", true)
            tryVerify(atEnd)
            // Someone reads further up: it stays there.
            view.contentY = 40
            root.height = 500
            verify(waitForPolish(root.Window.window))
            compare(view.contentY, 40)
        }

        function test_the_saved_card_is_as_tall_as_its_rows_and_stays_on_the_page() {
            AdbCommands.saved = JSON.stringify([{ id: "adb-1", name: "Model", command: "shell getprop" }])
            const card = at("adbSavedCard")
            const bottom = () => card.mapToItem(root, 0, 0).y + card.height
            // Wide, stacked, and wide again, as a window is dragged.
            for (const width of [1000, 600, 1000]) {
                root.width = width
                verify(waitForPolish(root.Window.window))
                verify(card.height > 40 && card.height < 160, width + ": " + card.height)
                verify(bottom() <= root.height - Theme.contentPadding + 0.5, width + ": " + bottom())
            }
            const many = []
            for (let i = 0; i < 40; i++)
                many.push({ id: "adb-" + i, name: "Command " + i, command: "shell echo " + i })
            AdbCommands.saved = JSON.stringify(many)
            verify(waitForPolish(root.Window.window))
            verify(card.height > 200, "it takes the room there is")
            verify(bottom() <= root.height - Theme.contentPadding + 0.5, "and no more: " + bottom())
        }

        function test_failures_arent_told_by_a_success_colour() {
            const progress = at("adbProgress")
            AdbCommands.show({ ended: { kind: "exit", code: 0 } })
            compare(progress.color, Theme.surfaceContentVariant)
            AdbCommands.show({ ended: { kind: "exit", code: 1 } })
            compare(progress.color, Theme.error)
            AdbCommands.show({ ended: { kind: "failed", text: "adb doesn't see Pixel." } })
            compare(progress.text, "adb doesn't see Pixel.")
            AdbCommands.show({ ended: { kind: "exit", code: -1 } })
            compare(progress.text, "Ended without an exit code")
        }

        function test_a_command_goes_on_when_the_page_is_left() {
            AdbCommands.run("phone-1", "install a.apk")
            AdbCommands.write("kept\n")
            const left = AdbCommands.left
            page.active = false
            compare(AdbCommands.left, left + 1)
            compare(AdbCommands.watched, "")
            compare(AdbCommands.stopped, [])
            page.active = true
            compare(AdbCommands.watched, "phone-1")
            compare(at("adbOutput").text, "kept\n")
            compare(AdbCommands.stopped, [])
        }

        function test_the_time_shows_while_it_runs_and_once_its_done() {
            const progress = at("adbProgress")
            AdbCommands.run("phone-1", "logcat")
            compare(progress.text, "Running…", "not in its first second")
            AdbCommands.ranFor = 65
            tryCompare(progress, "text", "Running… · 1:05")
            AdbCommands.ranFor = 134
            AdbCommands.show({ ended: { kind: "exit", code: 0 } })
            compare(progress.text, "Ended with exit code 0 · 2:14")
            compare(page.progress, "Ended with exit code 0", "a screen reader hears it without the time")
        }

        function test_an_install_says_how_far_it_is_and_then_installs() {
            const bar = at("adbBar")
            const amount = at("adbAmount")
            const far = (progress) => AdbCommands.show({ running: true, started: true, progress: progress })
            AdbCommands.run("phone-1", "install a.apk")
            verify(!bar.visible && !amount.visible, "nothing is made up")
            const total = 4 * 1024 * 1024 * 1024
            far({ step: "toPhone", done: total / 2, total: total, speed: 0 })
            verify(bar.visible && !bar.indeterminate)
            compare(bar.value, 0.5)
            compare(at("adbProgress").text, "Copying to the phone…")
            compare(amount.text, "50% · 2.0 GB of 4.0 GB")
            far({ step: "toPhone", done: total - 1, total: total, speed: 31 * 1024 * 1024 })
            compare(amount.text, "99% · 4.0 GB of 4.0 GB · 31 MB/s", "all of it only once it's there")
            far({ step: "installing", done: total, total: total, speed: 0 })
            compare(at("adbProgress").text, "Installing…")
            verify(bar.visible && bar.indeterminate)
            verify(!amount.visible)
            far({ step: "toPc", done: 2048, total: 0, speed: 0 })
            verify(bar.indeterminate, "of nobody knows how much")
            compare(amount.text, "2 KB")
            AdbCommands.show({ ended: { kind: "exit", code: 0 } })
            verify(!bar.visible && !amount.visible)
        }

        function test_a_quiet_command_says_its_still_running() {
            const note = at("adbNote")
            AdbCommands.run("phone-1", "shell sleep 60")
            AdbCommands.ranFor = 9
            AdbCommands.show({ running: true, started: true })
            verify(!note.visible)
            AdbCommands.ranFor = 10
            tryCompare(note, "text", "Still running, nothing printed yet.")
            verify(note.visible)
            AdbCommands.show({ running: true, started: true, progress: { step: "toPhone", done: 1, total: 2, speed: 0 } })
            verify(!note.visible, "the bar says it")
            AdbCommands.show({ running: true, started: true, printed: true })
            verify(!note.visible)
        }

        function test_paused_output_waits_and_the_command_goes_on() {
            const output = at("adbOutput")
            verify(!at("adbPause").visible)
            AdbCommands.run("phone-1", "logcat")
            AdbCommands.write("one\n")
            tryCompare(output, "text", "one\n")
            click("adbPause")
            AdbCommands.write("two\n")
            wait(500)
            compare(output.text, "one\n")
            compare(AdbCommands.stopped, [])
            compare(at("adbNote").text, "The output is paused. The command goes on.")
            // It ends meanwhile: what waits is still there to look at.
            AdbCommands.show({ ended: { kind: "exit", code: 0 } })
            compare(output.text, "one\n")
            click("adbPause")
            compare(output.text, "one\ntwo\n")
            verify(!at("adbPause").visible && !at("adbNote").visible)
        }

        function test_a_filter_shows_the_lines_that_have_it() {
            const output = at("adbOutput")
            AdbCommands.run("phone-1", "logcat")
            AdbCommands.write("W wifi\nD audio\nI WIFI\n")
            AdbCommands.show({ running: true, started: true })
            compare(output.text, "W wifi\nD audio\nI WIFI\n")
            click("adbFilter")
            tryCompare(at("adbFilterText"), "activeFocus", true)
            for (const c of "wifi")
                keyClick(c)
            compare(output.text, "W wifi\nI WIFI")
            keyClick("x")
            compare(output.text, "")
            compare(at("adbNote").text, "No line has “wifix”.")
            keyClick(Qt.Key_Escape)
            verify(!at("adbFilterBox").visible)
            compare(AdbCommands.filterText, "")
            compare(output.text, "W wifi\nD audio\nI WIFI\n")
            verify(at("adbCommand").activeFocus)
        }

        function test_saving_says_where_and_can_be_stopped() {
            const button = at("adbSaveOutput")
            verify(!button.enabled, "nothing to save")
            AdbCommands.run("phone-1", "logcat")
            verify(button.enabled)
            compare(button.label, "Save output to a file…")
            AdbCommands.show({ running: true, started: true, saving: "C:/logs/a.txt" })
            compare(at("adbNote").text, "Saving everything it prints to C:/logs/a.txt")
            compare(button.label, "Stop saving")
            click("adbSaveOutput")
            compare(AdbCommands.savesStopped, 1)
        }

        function test_another_phone_is_looked_for_when_its_chosen() {
            AdbCommands.write("the first phone's")
            page.deviceId = "phone-2"
            compare(AdbCommands.watched, "phone-2")
            at("adbCommand").text = "shell id"
            click("adbRun")
            compare(AdbCommands.ran, [["phone-2", "shell id"]])
        }

        function test_no_phone_or_another_pc_has_nothing_to_run_on() {
            verify(!at("adbEmpty").visible)
            page.deviceId = "a-pc"
            verify(at("adbEmpty").visible)
            verify(!at("adbCommand").visible)
            page.deviceId = ""
            verify(at("adbEmpty").visible)
        }

        function test_what_to_do_is_said_with_a_way_there() {
            compare(at("adbStatusAction").visible, false)
            AdbCommands.show({ status: { kind: "todo", text: "This PC has no adb yet.", action: "install" } })
            compare(at("adbStatus").text, "This PC has no adb yet.")
            click("adbStatusAction")
            compare(linkSpy.count, 1)
            compare(linkSpy.signalArguments[0][0], "settings:install_phone")
            AdbCommands.show({ status: { kind: "todo", text: "Off", action: "connection" } })
            click("adbStatusAction")
            compare(linkSpy.signalArguments[1][0], "settings:connection")
        }

        function test_the_arrows_bring_back_what_ran_and_then_the_draft() {
            const command = at("adbCommand")
            for (const line of ["shell one", "shell two"]) {
                AdbCommands.run("phone-1", line)
                AdbCommands.show({})
            }
            type("draft")
            keyClick(Qt.Key_Down)
            compare(command.text, "draft")
            keyClick(Qt.Key_Up)
            compare(command.text, "shell two")
            keyClick(Qt.Key_Up)
            compare(command.text, "shell one")
            keyClick(Qt.Key_Up)
            compare(command.text, "shell one", "the oldest")
            keyClick(Qt.Key_Down)
            keyClick(Qt.Key_Down)
            compare(command.text, "draft")
        }

        function test_a_command_is_saved_run_and_removed() {
            verify(!at("adbSavedCard").visible)
            at("adbCommand").text = "shell getprop ro.product.model"
            click("adbSave")
            tryCompare(at("adbName"), "activeFocus", true)
            for (const c of "Model")
                keyClick(c)
            keyClick(Qt.Key_Return)
            compare(JSON.parse(AdbCommands.saved),
                [{ id: "adb-1", name: "Model", command: "shell getprop ro.product.model" }])
            verify(!at("adbNaming").visible)
            tryCompare(at("adbSavedCard"), "visible", true)

            at("adbCommand").text = "something else"
            click("adbSavedRun:adb-1")
            compare(AdbCommands.ran, [["phone-1", "shell getprop ro.product.model"]])
            compare(at("adbCommand").text, "something else", "what's typed stays")
            verify(!at("adbSavedRun:adb-1").enabled, "one at a time")
            AdbCommands.show({})
            click("adbSavedRemove:adb-1")
            compare(AdbCommands.saved, "[]")
            tryCompare(at("adbSavedCard"), "visible", false)
        }

        function test_copy_and_clear() {
            verify(!at("adbCopy").enabled)
            AdbCommands.run("phone-1", "shell id")
            AdbCommands.write("uid=2000\n")
            AdbCommands.show({ ended: { kind: "exit", code: 0 } })
            tryCompare(at("adbOutput"), "text", "uid=2000\n")
            click("adbCopy")
            compare(AdbCommands.copied, ["phone-1"])
            click("adbClear")
            compare(at("adbOutput").text, "")
        }

        function test_a_pull_says_where_files_go() {
            verify(!at("adbFolder").visible)
            at("adbCommand").text = "pull /sdcard/a.txt"
            verify(at("adbFolder").visible)
            verify(at("adbFolder").text.indexOf("C:/Users/me/Downloads") > 0)
            at("adbCommand").text = "shell pull"
            verify(!at("adbFolder").visible)
        }

        function test_right_to_left_keeps_the_command_and_output_left_to_right() {
            holder.rtl = true
            AdbCommands.run("phone-1", "logcat")
            AdbCommands.write("I/Tag: text\n")
            const command = at("adbCommand")
            const output = at("adbOutput")
            tryCompare(output, "text", "I/Tag: text\n")
            compare(command.effectiveHorizontalAlignment, TextInput.AlignLeft)
            compare(output.effectiveHorizontalAlignment, TextEdit.AlignLeft)
            // The rest mirrors: the button is left of the box, and neither is off the page.
            const run = at("adbRun")
            const runX = run.mapToItem(root, 0, 0).x
            const boxX = command.mapToItem(root, 0, 0).x
            verify(runX < boxX, runX + " " + boxX)
            verify(runX >= 0 && boxX + command.width <= root.width)
        }

        function test_a_narrow_window_stacks_and_nothing_runs_off() {
            AdbCommands.saved = JSON.stringify([{ id: "adb-1", name: "Model", command: "shell getprop ro.product.model" }])
            root.width = 480
            root.height = 620
            wait(0)
            const command = at("adbCommand").mapToItem(root, 0, 0)
            const run = at("adbRun").mapToItem(root, 0, 0)
            verify(run.y > command.y + 20, "the buttons go under the box")
            AdbCommands.show({ status: { kind: "todo", text: "In Pixel's Developer options…", action: "connect" },
                reach: { linked: false, wireless: false, both: false, connecting: false, problem: "" } })
            page.linking = true
            verify(waitForPolish(root.Window.window))
            for (const name of ["adbStatus", "adbLinkAction", "adbPairingCode", "adbAddress", "adbPair", "adbConnect", "adbNewList", "adbCommand", "adbRun", "adbSave", "adbFilter", "adbClear", "adbProgress", "adbOutputView", "adbSavedCard", "adbSavedRemove:adb-1"]) {
                const item = at(name)
                const x = item.mapToItem(root, 0, 0).x
                verify(item.width > 0 && x >= 0 && x + item.width <= root.width + 0.5, name + " " + x + " " + item.width)
            }
            const output = at("adbOutputView").mapToItem(root, 0, 0)
            const saved = at("adbSavedCard").mapToItem(root, 0, 0)
            verify(output.y + at("adbOutputView").height <= saved.y, "the saved ones are under the output")
        }
    }

    // ---- The rail ----
    RailNavList { id: rail; visible: false; spacing: 4 }

    TestCase {
        name: "AdbPageInTheRail"
        when: windowShown

        function cleanup() { AdbCommands.reset(); Preferences.resetRailPages() }

        function test_its_in_the_sidebar_only_while_its_on() {
            AdbCommands.enabled = false
            verify(rail.shownPages.indexOf("adb") < 0)
            AdbCommands.enabled = true
            compare(rail.shownPages[rail.shownPages.length - 2], "adb", "last, before Settings")
            Preferences.moveRailPage("adb", 0)
            compare(rail.shownPages[1], "adb")
            AdbCommands.enabled = false
            verify(rail.shownPages.indexOf("adb") < 0)
            AdbCommands.enabled = true
            compare(rail.shownPages[1], "adb", "its place is kept")
        }

        function test_a_running_command_marks_it() {
            AdbCommands.enabled = true
            const item = root.find(rail, "navItem_adb")
            verify(!item.busy)
            compare(item.Accessible.name, "adb")
            AdbCommands.busy = true
            verify(item.busy && !root.find(rail, "navItem_home").busy)
            compare(item.Accessible.name, "adb, running")
        }
    }
}
