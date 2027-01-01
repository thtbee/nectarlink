// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import "../package/contents/code/widget.js" as Widget

// qmltestrunner -import desktop/plasma/tests/stubs -input desktop/plasma/tests
TestCase {
    name: "PlasmaWidget"

    function phone(id, more) {
        return Object.assign({ id: id, name: id, platform: "android", online: true, battery: { level: 50, charging: false } }, more)
    }

    function test_a_word_stays_one_word() {
        compare(Widget.quote("a b"), "'a b'")
        compare(Widget.quote("it's"), "'it'\\''s'")
        compare(Widget.quote("$(x) `y` \"z\"\n"), "'$(x) `y` \"z\"\n'")
        compare(Widget.quote("a\0b"), "'ab'")
        compare(Widget.command(["sh", ""]), "'sh' ''")
    }

    function test_paths_come_out_as_they_are_on_disk() {
        compare(Widget.pathOf("file:///home/a/100%25%20%23x%3F%0A%22b%22.txt"), "/home/a/100% #x?\n\"b\".txt")
        compare(Widget.pathOf("file://localhost/a"), "/a")
        for (const other of ["https://nectarlink.org/a", "file://server/share/a", "smb://server/a", "", "file:///%FF"])
            compare(Widget.pathOf(other), "", other)
    }

    function test_what_an_agent_answered() {
        compare(Widget.answer("{\"ok\":true}\n", 0).ok, true)
        compare(Widget.answer("{\"ok\":false,\"error\":\"api_off\"}", 3).error, "api_off")
        compare(Widget.answer("", 2).error, "too_old")
        compare(Widget.answer("", 1).error, "failed")
        compare(Widget.answer("null", 0).error, "failed")
    }

    function test_the_panel_is_about_the_chosen_device_or_a_connected_phone() {
        const away = phone("away", { online: false })
        const pc = phone("pc", { platform: "linux" })
        const here = phone("here")
        compare(Widget.shownDevice([], ""), null)
        compare(Widget.shownDevice([away, pc, here], "").id, "here")
        compare(Widget.shownDevice([away, pc], "").id, "pc")
        compare(Widget.shownDevice([away], "").id, "away")
        compare(Widget.shownDevice([away, pc, here], "away").id, "away")
        compare(Widget.shownDevice([away, here], "unpaired").id, "here")
    }

    function test_only_a_connected_phone_that_says_so_has_notifications_to_clear() {
        verify(Widget.clearable(phone("a", { clearable: true })))
        verify(!Widget.clearable(phone("a", { clearable: false })))
        verify(!Widget.clearable(phone("a")), "NectarLink before 0.1.9 doesn't say")
        verify(!Widget.clearable(phone("a", { clearable: true, online: false })))
        verify(!Widget.clearable(null))
    }

    function test_a_device_is_found_by_its_id_wherever_it_is_in_the_list() {
        const a = phone("a")
        const b = phone("b")
        compare(Widget.withId([a, b], "a").id, "a")
        compare(Widget.withId([b, a], "a").id, "a")
        compare(Widget.withId([b], "a"), null)
        compare(Widget.withId([a, b], ""), null)
    }

    function test_pasted_files_go_where_the_person_is() {
        const a = phone("a")
        const b = phone("b")
        compare(Widget.pasteTarget([a, b], "b", "a", "a").id, "b", "the keyboard's button")
        compare(Widget.pasteTarget([a, b], "", "b", "a").id, "b", "under the pointer")
        compare(Widget.pasteTarget([a, b], "", "", "b").id, "b", "chosen in the settings")
        compare(Widget.pasteTarget([a], "", "", "").id, "a", "the only one")
        compare(Widget.pasteTarget([a], "", "", "unpaired").id, "a")
        compare(Widget.pasteTarget([a, b], "", "", ""), null, "nobody can tell")
        compare(Widget.pasteTarget([a, b], "", "", "unpaired"), null)
        compare(Widget.pasteTarget([], "", "", ""), null)
    }

    function test_the_charge_is_only_known_while_connected() {
        compare(Widget.level(phone("a")), 50)
        compare(Widget.level(phone("a", { online: false })), -1)
        compare(Widget.level(phone("a", { battery: null })), -1)
        compare(Widget.level(null), -1)
        verify(Widget.low(phone("a", { battery: { level: 20, charging: false } })))
        verify(!Widget.low(phone("a", { battery: { level: 20, charging: true } })))
        verify(!Widget.low(phone("a", { battery: { level: 21, charging: false } })))
    }

    Component {
        id: lists
        ListModel {}
    }

    function keys(model) {
        const found = []
        for (let i = 0; i < model.count; i++)
            found.push(model.get(i).key)
        return found.join(" ")
    }

    function test_a_notification_keeps_its_row_wherever_it_moves() {
        const model = createTemporaryObject(lists, this)
        const removed = []
        model.rowsRemoved.connect((parent, first, last) => removed.push(first))
        const entry = (key, text) => ({ key: key, text: text || key })
        Widget.sync(model, [entry("a"), entry("b")])
        compare(keys(model), "a b")
        // A newer one, and an older one that says something else and moves up.
        Widget.sync(model, [entry("c"), entry("b", "again"), entry("a")])
        compare(keys(model), "c b a")
        compare(JSON.parse(model.get(1).entry).text, "again")
        compare(removed.length, 0)
        Widget.sync(model, [entry("a")])
        compare(keys(model), "a")
        Widget.sync(model, [])
        compare(model.count, 0)
    }

    function test_a_phone_lists_its_own_notifications() {
        const all = [{ deviceId: "a", key: "1" }, { deviceId: "b", key: "2" }]
        compare(Widget.notificationsOf(all, phone("b")).map(n => n.key), ["2"])
        compare(Widget.notificationsOf(null, phone("b")), [])
        compare(Widget.notificationsOf(undefined, phone("b")), [])
        verify(Widget.hasNotifications({ api: 4 }))
        verify(!Widget.hasNotifications({ api: 3 }))
        verify(!Widget.hasNotifications(null))
    }

    function test_a_name_is_one_line() {
        compare(Widget.oneLine(" a\n b\t"), "a b")
    }
}
