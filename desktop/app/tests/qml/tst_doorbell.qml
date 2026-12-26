// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The doorbell on this PC: what its row says, and the number to compare while
// an iPhone pairs.
Item {
    id: root
    width: 1000
    height: 800

    Component { id: sheetComponent; DoorbellPairingSheet {} }

    TestCase {
        name: "Doorbell"
        when: windowShown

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
        function stands(doorbell) {
            IphoneBluetooth.doorbells = { iphone: doorbell }
            IphoneBluetooth.revision++
        }
        function press(item) {
            tryVerify(() => item.visible && item.width > 0 && item.interactive, 3000, item.objectName + " can be pressed")
            let last = ""
            for (let same = 0, turns = 0; same < 3 && turns < 40; turns++) {
                const at = item.mapToItem(root, 0, 0)
                same = last === at.x + "," + at.y ? same + 1 : 0
                last = at.x + "," + at.y
                wait(30)
            }
            mouseClick(item)
        }

        function init() {
            IphoneBluetooth.reset()
            DeviceList.clear()
            DeviceList.append({ deviceId: "iphone", name: "Anna's iPhone", os: "ios", kind: "phone", online: false, asleep: true })
            DeviceList.revision += 1
        }
        function cleanup() {
            IphoneBluetooth.reset()
            DeviceList.clear()
            DeviceList.revision += 1
        }

        function test_its_row_says_how_it_stands() {
            verify(Iphone.doorbellWords("iphone").indexOf("Turn it on in NectarLink on the iPhone") > 0)
            verify(!Iphone.canWake("iphone") && !Iphone.wakes("iphone"))
            const words = {}
            for (const status of ["near", "away", "bluetoothOff", "noBluetooth"]) {
                stands({ set: true, status: status, waking: false })
                words[Iphone.doorbellWords("iphone")] = status
                verify(Iphone.canWake("iphone"))
                compare(Iphone.wakes("iphone"), status === "near")
            }
            compare(Object.keys(words).length, 4)
        }

        function test_both_numbers_are_compared_data() {
            return [{ tag: "same", button: "pairingYes", call: "answerPairing:true" },
                    { tag: "another", button: "pairingNo", call: "answerPairing:false" }]
        }
        function test_both_numbers_are_compared(data) {
            IphoneBluetooth.pairing = JSON.stringify({ device: "iphone", code: "000042" })
            const sheet = createTemporaryObject(sheetComponent, root)
            verify(sheet)
            tryVerify(() => sheet.opened && sheet.entrance === 1)
            compare(find(sheet, "pairingTitle").text, "Pair Anna's iPhone over Bluetooth")
            compare(sheet.code, "000042")
            press(find(sheet, data.button))
            compare(IphoneBluetooth.calls, [data.call])
            tryVerify(() => !sheet.opened)
        }

        // Time ran out: the question goes by itself, and nothing is answered.
        function test_the_question_goes_when_its_over() {
            IphoneBluetooth.pairing = JSON.stringify({ device: "iphone", code: "000042" })
            const sheet = createTemporaryObject(sheetComponent, root)
            tryVerify(() => sheet.opened)
            IphoneBluetooth.pairing = "null"
            tryVerify(() => !sheet.opened)
            compare(IphoneBluetooth.calls, [])
        }
    }
}
