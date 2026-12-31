// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The pages' device while the list is sorted again: the list and the selected
// row are told one after the other, in either order, and a page never sees
// the other device in between.
Item {
    id: root

    ShownDevice { id: device }

    // A page as the main window wires it.
    Item {
        id: page
        property string deviceId: device.deviceId
        property string deviceName: device.name
        property var seen: []
        onDeviceIdChanged: seen = seen.concat([deviceId])
    }

    TestCase {
        name: "ShownDevice"

        function list(ids) {
            DeviceList.clear()
            for (const id of ids)
                DeviceList.append({ deviceId: id, name: "Name of " + id })
            DeviceList.revision++
        }
        // As DeviceList.refresh does it: the rows change in place. (This
        // stand-in tells of each row, the app's only of all: so it's the IDs
        // that are counted, and the name is looked at afterwards.)
        function sortRows(ids) {
            ids.forEach((id, row) => DeviceList.set(row, { deviceId: id, name: "Name of " + id }))
            DeviceList.revision++
        }
        // As AppController does it when a device is selected or its row moves.
        function select(id, row) {
            AppController.selectedDeviceId = id
            AppController.currentDevice = row
        }

        function init() {
            list(["a", "b"])
            select("a", 0)
            compare(page.deviceId, "a")
            compare(page.deviceName, "Name of a")
            page.seen = []
        }
        function cleanup() {
            DeviceList.clear()
            select("", 0)
        }

        function test_sorted_again_data() {
            return [{ tag: "the list first", listFirst: true }, { tag: "the row first", listFirst: false }]
        }
        function test_sorted_again(data) {
            for (const [ids, row] of [[["b", "a"], 1], [["a", "b"], 0]]) {
                if (data.listFirst) {
                    sortRows(ids)
                    select("a", row)
                } else {
                    select("a", row)
                    sortRows(ids)
                }
                compare(page.seen, [], "a page saw another device")
                compare(page.deviceId, "a")
                compare(page.deviceName, "Name of a")
            }
        }

        function test_another_device_is_picked() {
            select("b", 1)
            compare(page.deviceId, "b")
            compare(page.deviceName, "Name of b")
            compare(page.seen, ["b"])
        }

        function test_a_new_name_shows() {
            DeviceList.set(0, { deviceId: "a", name: "Work phone" })
            DeviceList.revision++
            compare(page.deviceName, "Work phone")
            compare(page.seen, [])
        }

        function test_the_last_device_goes() {
            DeviceList.clear()
            DeviceList.revision++
            compare(page.deviceId, "")
            select("", 0)
            compare(page.deviceId, "")
            compare(page.deviceName, "")
        }
    }
}
