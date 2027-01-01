// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Lock, unlock and wake (#36): Unlock this PC with the phone shows
// whenever the phone offers it, also when its section was folded as the card
// was made (it once stayed hidden for good, a blank gap in its place). When
// it isn't offered, one line says why, and the card has no gap.
Item {
    id: root
    width: 640
    height: 900

    SettingsLogic {
        id: logic
    }

    // A folded section: hidden while the cards are made, like Settings' own.
    Item {
        id: section
        width: 600
        height: cards.implicitHeight
        visible: false

        FeatureDeviceCards {
            id: cards
            width: parent.width
            logic: logic
            kinds: ["phone", "tablet"]
            rows: [
                { toggle: "pc_actions", feature: "device.pc_actions", kinds: ["phone", "tablet"],
                  title: "Lock, sleep and wake PC", description: "From the phone or its quick settings." },
                { toggle: "unlock", feature: "device.unlock", kinds: [] }
            ]
            extra: Component {
                UnlockExtra {
                    objectName: "unlockExtra"
                    logic: logic
                    unlockDescription: "Unlock the lock screen with your fingerprint on the phone."
                }
            }
        }
    }

    TestCase {
        name: "UnlockExtra"
        when: windowShown

        readonly property bool unlockHere: Qt.platform.os === "windows" || Qt.platform.os === "linux"

        function showPhone(toggles, unavailable) {
            DeviceList.clear()
            tryVerify(() => logic.devices.length === 0)
            section.visible = false
            AppController.deviceTogglesFor = { p1: toggles }
            AppController.unlockUnavailableFor = { p1: unavailable }
            AppController.peerPermissionsFor = { p1: { power: "assist", permissions: [], allows: [], canAsk: true } }
            AppController.featureStates = {
                "p1:device.pc_actions": { state: "available" },
                "p1:device.unlock": { state: "available" }
            }
            DeviceList.append({ deviceId: "p1", name: "Galaxy A35 5G", kind: "phone", os: "android", online: true,
                                 proximity: "", awayControl: false })
            tryVerify(() => logic.devices.length === 1)
            AppController.capsRevision++
            // The section opens after the card was made.
            section.visible = true
            waitForRendering(cards, 500)
        }

        function cleanup() {
            DeviceList.clear()
            tryVerify(() => logic.devices.length === 0)
            AppController.unlockUnavailableFor = ({})
            AppController.unlockSetUpFor = ({})
            AppController.unlockSetUpCalls = []
            AppController.needsProgramFiles = false
            Updater.onlyMe = false
        }

        function extra() { return findChild(cards, "unlockExtra") }
        function row() { return findChild(cards, "unlockRow") }
        function line() { return findChild(cards, "unlockUnavailable") }
        function setup() { return findChild(cards, "unlockSetup") }

        function test_the_row_shows_when_offered_even_after_a_folded_section_opens() {
            if (!unlockHere)
                skip("Unlocking with the phone is on Windows and Linux")
            showPhone([{ name: "pc_actions", on: true }, { name: "unlock", on: false }], "")
            tryCompare(row(), "visible", true)
            compare(row().title, "Unlock this PC with the phone")
            verify(!line().visible)
            verify(findChild(cards, "unlockToggle").enabled)
        }

        // Installed only for this account (#901), Windows can't load its sign-in part.
        function test_a_copy_for_one_account_offers_one_for_everyone() {
            if (Qt.platform.os !== "windows")
                skip("NectarLink is only installed that way on Windows")
            showPhone([{ name: "pc_actions", on: true }, { name: "unlock", on: false }], "")
            tryCompare(row(), "visible", true)
            verify(!findChild(cards, "unlockForEveryone").visible)
            AppController.needsProgramFiles = true
            Updater.onlyMe = true
            showPhone([{ name: "pc_actions", on: true }, { name: "unlock", on: false }], "")
            const button = findChild(cards, "unlockForEveryone")
            tryCompare(button, "visible", true)
            verify(row().description.indexOf("for everyone") >= 0, row().description)
            verify(!findChild(cards, "unlockToggle").enabled)
            const before = Updater.installForEveryoneCalls
            mouseClick(button)
            compare(Updater.installForEveryoneCalls, before + 1)
        }

        function test_turning_it_on_shows_its_setup_on_windows() {
            if (!unlockHere)
                skip("Unlocking with the phone is on Windows and Linux")
            showPhone([{ name: "pc_actions", on: true }, { name: "unlock", on: false }], "")
            tryCompare(row(), "visible", true)
            mouseClick(findChild(cards, "unlockToggle"))
            compare(AppController.deviceToggles("p1")[1].on, true)
            tryCompare(setup(), "visible", Qt.platform.os === "windows")
        }

        function test_a_phone_that_cant_says_why_without_a_gap() {
            if (!unlockHere)
                skip("Unlocking with the phone is on Windows and Linux")
            showPhone([{ name: "pc_actions", on: true }], "phone")
            tryCompare(line(), "visible", true)
            compare(line().text, "Galaxy A35 5G can't unlock this PC: it needs Android 11 or later and a fingerprint that Android counts as strong, set up on the phone.")
            verify(!row().visible)
            verify(!setup().visible)
            // Nothing hidden takes room: the line sits right under the divider
            // and the card's extra ends with it.
            verify(line().y <= 2, "line at " + line().y)
            compare(extra().implicitHeight, line().y + line().height)
        }

        function test_a_linux_pc_without_its_screen_lock_part_says_so() {
            showPhone([{ name: "pc_actions", on: true }], "linux_setup")
            tryCompare(line(), "visible", true)
            compare(line().text, "Galaxy A35 5G can't unlock this PC yet: the screen-lock part isn't set up here. The Linux phone unlock guide has the steps.")
        }

        function test_a_mac_says_where_unlocking_works() {
            showPhone([{ name: "pc_actions", on: true }], "platform")
            tryCompare(line(), "visible", true)
            compare(line().text, "Unlocking with the phone works on Windows and Linux PCs.")
        }

        function test_with_nothing_to_say_the_extra_takes_no_room() {
            showPhone([{ name: "pc_actions", on: true }], "")
            verify(!line().visible)
            verify(!row().visible)
            compare(extra().implicitHeight, 0)
        }

        function test_the_space_goes_when_the_phone_stops_offering_it() {
            if (!unlockHere)
                skip("Unlocking with the phone is on Windows and Linux")
            showPhone([{ name: "pc_actions", on: true }, { name: "unlock", on: true }], "")
            tryCompare(row(), "visible", true)
            AppController.deviceTogglesFor = { p1: [{ name: "pc_actions", on: true }] }
            AppController.unlockUnavailableFor = { p1: "phone" }
            AppController.capsRevision++
            tryCompare(line(), "visible", true)
            verify(!row().visible)
            verify(!setup().visible)
            // The Column lays out again on the next frame.
            tryVerify(() => extra().implicitHeight === line().y + line().height, 1000,
                      "the card ends under the line")
        }

        function test_enter_on_empty_password_does_not_submit_and_non_empty_does() {
            if (Qt.platform.os !== "windows")
                skip("Windows password setup is on Windows only")
            showPhone([{ name: "pc_actions", on: true }, { name: "unlock", on: true }], "")
            tryCompare(setup(), "visible", true)

            const field = findChild(cards, "unlockPassword")
            const button = findChild(cards, "unlockSetUpButton")
            verify(field !== null && button !== null)
            compare(field.Accessible.name, "Account password")
            verify(field.Accessible.description.includes("Microsoft account"))
            verify(field.Accessible.description.includes("not your PIN"))
            verify(field.Accessible.description.includes("only your phone has the key"))
            verify(!button.enabled)

            field.forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(AppController.unlockSetUpCalls.length, 0, "empty Enter does not submit")
            verify(!setup().busy)

            field.text = "secret"
            verify(button.enabled)
            keyClick(Qt.Key_Return)
            compare(AppController.unlockSetUpCalls.length, 1)
            compare(AppController.unlockSetUpCalls[0].password, "secret")
            verify(setup().busy)

            // Pressing Enter while busy also stays ignored.
            keyClick(Qt.Key_Return)
            compare(AppController.unlockSetUpCalls.length, 1)

            AppController.unlockResult("p1", "wrong_password")
            verify(setup().failed)
            verify(setup().message.includes("account password"))
            verify(setup().message.includes("PIN"))
        }

        function test_done_binding_stays_reactive_after_unlock_result() {
            if (Qt.platform.os !== "windows")
                skip("Windows password setup is on Windows only")
            showPhone([{ name: "pc_actions", on: true }, { name: "unlock", on: true }], "")
            tryCompare(setup(), "visible", true)
            verify(!setup().done)

            AppController.unlockSetUpFor = { p1: true }
            AppController.unlockResult("p1", "done")
            verify(setup().done, "done updates when setup finishes")

            // Turning the toggle off unregisters without emitting unlockResult;
            // turning it back on must still re-read unlockSetUp().
            AppController.unlockSetUpFor = { p1: false }
            AppController.setDeviceToggle("p1", "unlock", false)
            verify(!setup().done)
            AppController.setDeviceToggle("p1", "unlock", true)
            verify(!setup().done, "done stays reactive instead of sticking true")
        }
    }
}
