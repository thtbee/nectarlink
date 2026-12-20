// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Settings › General › Hide tray icon (#1514): off by default, toggles
// Preferences.hideTrayIcon, hides the main tray icon options while keeping
// the media tray option on Windows/Linux, and disables keep-in-tray with an
// explanation that closing the window quits NectarLink.
Item {
    id: root
    width: 1100
    height: 800

    Component {
        id: pageComponent
        SettingsPage {
            width: root.width
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "HideTrayIcon"
        when: windowShown

        function init() {
            Preferences.settingsLayout = "sidebar"
            Preferences.newSettings = "[]"
            Preferences.hideTrayIcon = false
            Preferences.closeToTray = true
            Preferences.closeChoiceMade = true
            AppController.trayAvailable = true
        }

        function cleanup() {
            Preferences.hideTrayIcon = false
            Preferences.closeToTray = true
            AppController.trayAvailable = true
        }

        function findByObjectName(item, name) {
            if (!item)
                return null
            if (item.objectName === name)
                return item
            for (let i = 0; i < item.children.length; i++) {
                const found = findByObjectName(item.children[i], name)
                if (found)
                    return found
            }
            return null
        }

        function findToggleIn(item) {
            if (!item)
                return null
            if (item.Accessible && item.Accessible.role === Accessible.CheckBox)
                return item
            for (let i = 0; i < item.children.length; i++) {
                const found = findToggleIn(item.children[i])
                if (found)
                    return found
            }
            return null
        }

        function openGeneral() {
            const page = createTemporaryObject(pageComponent, root)
            verify(page, "SettingsPage loads")
            page.currentSection = "general"
            tryVerify(() => page.sectionItem("general").loaded, 5000, "general section loads")
            waitForPolish(page.sectionItem("general"))
            return page
        }

        function test_off_by_default_and_shows_main_tray_options() {
            const page = openGeneral()
            const row = page.findRow("general", "hide-tray-icon")
            verify(row !== null, "hide-tray-icon row exists")
            const sw = findToggleIn(row)
            verify(sw !== null, "hide-tray-icon toggle exists")
            verify(!sw.checked)
            verify(!Preferences.hideTrayIcon)

            const mainOptions = findByObjectName(page.sectionItem("general").bodyItem, "main-tray-options")
            verify(mainOptions !== null)
            verify(mainOptions.visible, "main tray options show when icon is visible")

            const closeRow = page.findRow("general", "on-close")
            verify(closeRow !== null)
            compare(closeRow.value, "keep")
            verify(!closeRow.trayHidden)
        }

        function test_toggling_hides_and_restores_tray_options() {
            const page = openGeneral()
            const row = page.findRow("general", "hide-tray-icon")
            const sw = findToggleIn(row)
            const mainOptions = findByObjectName(page.sectionItem("general").bodyItem, "main-tray-options")
            const closeRow = page.findRow("general", "on-close")
            const mediaRow = page.findRow("general", "media-tray")
            verify(sw !== null && mainOptions !== null && closeRow !== null)

            sw.flip()
            waitForPolish(page.sectionItem("general"))
            verify(Preferences.hideTrayIcon)
            verify(sw.checked)
            verify(!mainOptions.visible, "main tray icon options hide while the icon is hidden")
            verify(closeRow.trayHidden)
            compare(closeRow.value, "quit")
            verify(closeRow.description.indexOf("hidden") >= 0, closeRow.description)
            if (!page.onMac) {
                verify(mediaRow !== null)
                verify(mediaRow.visible, "media tray option stays available")
            }

            sw.flip()
            waitForPolish(page.sectionItem("general"))
            verify(!Preferences.hideTrayIcon)
            verify(!sw.checked)
            verify(mainOptions.visible, "main tray icon options return when shown again")
            verify(!closeRow.trayHidden)
            compare(closeRow.value, "keep")
        }

        function test_search_finds_hide_tray_icon() {
            const page = openGeneral()
            const found = page.findSettings("hide tray icon")
            verify(found.some((r) => r.section === "general" && r.item && r.item.objectName === "hide-tray-icon"))
        }
    }
}
