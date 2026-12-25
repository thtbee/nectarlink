// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Clipboard › Apps kept out of clipboard history (#1279):
// hidden where the OS can't report clipboard owners (Linux, macOS), and on
// Windows opens a list editor with currently running windowed apps, a
// browse-for-.exe fallback, and per-entry Remove.
Item {
    id: root
    width: 640
    height: 600

    ClipboardExcludedAppsRow {
        id: rowLoader
        width: parent.width
        onOpenEditor: sheet.show()
    }

    ClipboardExcludedAppsSheet {
        id: sheet
    }

    TestCase {
        name: "ClipboardExcludedApps"
        when: windowShown

        // The sheet's card springs in; a click mid-spring misses its target.
        property bool savedReduceMotion: false
        function initTestCase() { savedReduceMotion = Appearance.reduceMotion }
        function cleanupTestCase() { Appearance.reduceMotion = savedReduceMotion }

        function init() {
            Appearance.reduceMotion = true
            Preferences.clipboardExcludedAppsSupported = true
            Preferences.clipboardExcludedApps = "[]"
            Preferences.stubRunningClipboardApps = [
                { exe: "KeePassXC.exe", name: "KeePassXC", icon: "" },
                { exe: "chrome.exe", name: "Google Chrome", icon: "" }
            ]
            rowLoader.available = Qt.binding(() => Preferences.clipboardExcludedAppsSupported)
            sheet.close()
        }

        function test_hidden_when_platform_does_not_report_clipboard_owner() {
            Preferences.clipboardExcludedAppsSupported = false
            verify(!rowLoader.active)
            verify(!rowLoader.visible)
            compare(rowLoader.item, null)
        }

        function test_row_shows_count_and_search_metadata() {
            verify(rowLoader.active)
            const listRow = findChild(rowLoader, "clipboard-excluded-apps")
            verify(listRow !== null)
            compare(listRow.title, "Apps kept out of clipboard history")
            compare(listRow.newKey, "clipboard-excluded-apps")
            verify(listRow.searchKeywords.indexOf("exclude") >= 0)
            verify(listRow.description.indexOf("never saved to clipboard history") >= 0)

            Preferences.addClipboardExcludedApp("KeePassXC.exe")
            verify(listRow.description.indexOf("1 on the list") >= 0)

            Preferences.addClipboardExcludedApp("chrome.exe")
            verify(listRow.description.indexOf("2 on the list") >= 0)
        }

        function test_late_scan_respects_an_app_added_while_loading() {
            sheet.runningApps = []
            sheet.show()
            sheet.openPicker()
            verify(sheet.scanning)
            Preferences.addClipboardExcludedApp("chrome.exe")
            tryCompare(sheet, "scanning", false)
            compare(sheet.availableRunningApps.length, 1)
            compare(sheet.availableRunningApps[0].exe, "KeePassXC.exe")
        }

        function test_add_from_running_apps_and_remove() {
            const manageBtn = findChild(rowLoader, "manageExcludedAppsButton")
            verify(manageBtn !== null)
            mouseClick(manageBtn)
            verify(sheet.opened)
            verify(!sheet.picking)
            compare(sheet.excludedApps.length, 0)

            const addBtn = findChild(sheet, "addExcludedAppButton")
            verify(addBtn !== null)
            waitForPolish(sheet)
            mouseClick(addBtn)
            verify(sheet.picking)
            tryVerify(() => sheet.availableRunningApps.length === 2)

            tryVerify(() => findChild(sheet, "pickRunningApp:KeePassXC.exe") !== null)
            const pickKeepass = findChild(sheet, "pickRunningApp:KeePassXC.exe")
            // The list lays its rows out after they're made; a click before that misses.
            waitForPolish(findChild(sheet, "runningAppsList"))
            mouseClick(pickKeepass)
            verify(!sheet.picking)
            compare(sheet.excludedApps.length, 1)
            compare(sheet.excludedApps[0].exe, "KeePassXC.exe")
            compare(sheet.excludedApps[0].name, "KeePassXC")

            // Opening the picker again omits apps already on the list.
            waitForPolish(sheet)
            mouseClick(addBtn)
            verify(sheet.picking)
            compare(sheet.availableRunningApps.length, 1)
            compare(sheet.availableRunningApps[0].exe, "chrome.exe")

            // Back returns to the excluded list.
            const backBtn = findChild(sheet, "backToExcludedListButton")
            verify(backBtn !== null)
            waitForPolish(sheet)
            mouseClick(backBtn)
            verify(!sheet.picking)

            // Browsing for a .exe URL adds by file name and deduplicates case-insensitively.
            sheet.addApp("file:///C:/Program%20Files/Bitwarden/Bitwarden.exe")
            compare(sheet.excludedApps.length, 2)
            compare(sheet.excludedApps[1].exe, "Bitwarden.exe")
            sheet.addApp("bitwarden.exe")
            compare(sheet.excludedApps.length, 2)

            // Remove deletes an entry.
            tryVerify(() => findChild(sheet, "removeExcludedApp:KeePassXC.exe") !== null)
            const removeBtn = findChild(sheet, "removeExcludedApp:KeePassXC.exe")
            waitForPolish(findChild(sheet, "excludedAppsList"))
            mouseClick(removeBtn)
            compare(sheet.excludedApps.length, 1)
            compare(sheet.excludedApps[0].exe, "Bitwarden.exe")
        }

        function findSegmentLabel(parentItem, text) {
            if (!parentItem)
                return null
            if (parentItem.objectName === "segmentedLabel" && parentItem.text === text)
                return parentItem
            const kids = parentItem.children || []
            for (let i = 0; i < kids.length; i++) {
                const hit = findSegmentLabel(kids[i], text)
                if (hit !== null)
                    return hit
            }
            return null
        }

        function test_per_app_mode_toggle_between_excluded_and_history_only() {
            // Open first: adding apps rewords the row, which moves its button.
            // The button itself is covered by test_add_from_running_apps_and_remove;
            // here the row was just reloaded, so open the sheet the way it does.
            rowLoader.openEditor()
            tryVerify(() => sheet.opened)
            Preferences.addClipboardExcludedApp("KeePassXC.exe")
            Preferences.addClipboardExcludedApp("chrome.exe")
            compare(sheet.excludedApps.length, 2)
            compare(sheet.excludedApps[0].mode, "excluded")
            compare(sheet.excludedApps[1].mode, "excluded")

            tryVerify(() => findChild(sheet, "excludedAppMode:chrome.exe") !== null)
            const chromeToggle = findChild(sheet, "excludedAppMode:chrome.exe")
            compare(chromeToggle.value, "excluded")

            waitForPolish(findChild(sheet, "excludedAppsList"))
            const historyOnlyLabel = findSegmentLabel(chromeToggle, "History only")
            verify(historyOnlyLabel !== null)
            // Segmented's own tests cover clicks; here pick as its tap does.
            chromeToggle.picked("history_only")
            // A new mode rebuilds the list, so look the toggle up again.
            tryVerify(() => findChild(sheet, "excludedAppMode:chrome.exe")?.value === "history_only")
            compare(sheet.excludedApps[1].mode, "history_only")
            // Other apps keep their own mode.
            compare(sheet.excludedApps[0].mode, "excluded")

            const toggleAgain = findChild(sheet, "excludedAppMode:chrome.exe")
            verify(findSegmentLabel(toggleAgain, "Excluded") !== null)
            toggleAgain.picked("excluded")
            tryVerify(() => findChild(sheet, "excludedAppMode:chrome.exe")?.value === "excluded")
            compare(sheet.excludedApps[1].mode, "excluded")
        }

        function test_app_icons_load_asynchronously_with_placeholder() {
            const tinyPng = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4v4DhPwgzwBgAX4oKeUfxrOMAAAAASUVORK5CYII="
            Preferences.stubRunningClipboardApps = [
                { exe: "KeePassXC.exe", name: "KeePassXC", icon: tinyPng },
                { exe: "chrome.exe", name: "Google Chrome", icon: "" }
            ]
            Preferences.clipboardExcludedApps = JSON.stringify([
                { exe: "Bitwarden.exe", name: "Bitwarden", icon: tinyPng, mode: "excluded" },
                { exe: "notepad.exe", name: "Notepad", icon: "", mode: "excluded" }
            ])

            sheet.show()
            tryVerify(() => sheet.opened)
            tryVerify(() => findChild(sheet, "excludedAppIconImage:Bitwarden.exe") !== null
                      && findChild(sheet, "excludedAppIconImage:notepad.exe") !== null)
            const excludedImg = findChild(sheet, "excludedAppIconImage:Bitwarden.exe")
            const excludedPlaceholder = findChild(sheet, "excludedAppIconPlaceholder:Bitwarden.exe")
            const emptyExcludedImg = findChild(sheet, "excludedAppIconImage:notepad.exe")
            const emptyExcludedPlaceholder = findChild(sheet, "excludedAppIconPlaceholder:notepad.exe")
            verify(excludedImg && excludedPlaceholder && emptyExcludedImg && emptyExcludedPlaceholder)
            compare(excludedImg.asynchronous, true)
            compare(emptyExcludedImg.asynchronous, true)
            verify(!emptyExcludedImg.visible && emptyExcludedPlaceholder.visible)
            tryVerify(() => excludedImg.status === Image.Ready)
            verify(excludedImg.visible && !excludedPlaceholder.visible)

            sheet.openPicker()
            tryVerify(() => sheet.picking)
            tryVerify(() => findChild(sheet, "pickAppIconImage:KeePassXC.exe") !== null
                      && findChild(sheet, "pickAppIconImage:chrome.exe") !== null)
            const pickImg = findChild(sheet, "pickAppIconImage:KeePassXC.exe")
            const pickPlaceholder = findChild(sheet, "pickAppIconPlaceholder:KeePassXC.exe")
            const emptyPickImg = findChild(sheet, "pickAppIconImage:chrome.exe")
            const emptyPickPlaceholder = findChild(sheet, "pickAppIconPlaceholder:chrome.exe")
            verify(pickImg && pickPlaceholder && emptyPickImg && emptyPickPlaceholder)
            compare(pickImg.asynchronous, true)
            compare(emptyPickImg.asynchronous, true)
            verify(!emptyPickImg.visible && emptyPickPlaceholder.visible)
            tryVerify(() => pickImg.status === Image.Ready)
            verify(pickImg.visible && !pickPlaceholder.visible)
        }
    }
}
