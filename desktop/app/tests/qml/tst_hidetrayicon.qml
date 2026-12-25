// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › General › Hide tray icon (#1514): off by default, toggles
// Preferences.hideTrayIcon at once, hides the main tray icon's own options
// while keeping Media tray icon available, adapts the close/autostart copy,
// and stays findable via Settings search.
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

    FirstCloseSheet {
        id: firstCloseSheet
    }

    TestCase {
        name: "HideTrayIcon"
        when: windowShown

        function makePage() {
            const page = createTemporaryObject(pageComponent, root)
            verify(page, "SettingsPage loads")
            page.showSection("general")
            tryVerify(() => page.sectionItem("general").loaded, 5000, "General section builds")
            waitForPolish(page)
            return page
        }

        function init() {
            Preferences.hideTrayIcon = false
            Preferences.closeToTray = true
            Preferences.closeChoiceMade = false
            Preferences.mediaTray = false
            Preferences.settingsLayout = "sidebar"
            firstCloseSheet.close()
        }

        function cleanup() {
            Preferences.hideTrayIcon = false
            Preferences.closeToTray = true
            Preferences.closeChoiceMade = false
            Preferences.mediaTray = false
            Preferences.settingsLayout = "sidebar"
            firstCloseSheet.close()
        }

        function test_switch_is_off_by_default_with_plain_description() {
            const page = makePage()
            const row = page.findRow("general", "hide-tray-icon")
            const sw = findChild(page, "hideTrayIconSwitch")
            const trayOptions = findChild(page, "trayOptionsBlock")
            verify(row !== null, "Hide tray icon row exists in General")
            verify(sw !== null, "Hide tray icon switch exists")
            verify(trayOptions !== null, "tray options block exists")
            compare(row.newKey, "hide-tray-icon")
            verify(!Preferences.hideTrayIcon)
            verify(!sw.checked)
            verify(trayOptions.visible, "tray icon options show while icon is visible")
            verify(row.description.length > 0, "description explains how to reach NectarLink")
        }

        function test_toggling_switch_updates_preference_and_tray_options_immediately() {
            const page = makePage()
            const sw = findChild(page, "hideTrayIconSwitch")
            const trayOptions = findChild(page, "trayOptionsBlock")
            const closeRow = page.findRow("general", "on-close")
            verify(sw && trayOptions && closeRow)

            // Turn on: hides main tray icon options and updates close wording.
            sw.forceActiveFocus(Qt.TabFocusReason)
            verify(sw.activeFocus)
            keyClick(Qt.Key_Space)
            verify(Preferences.hideTrayIcon)
            verify(sw.checked)
            verify(!trayOptions.visible, "main tray options hide while tray icon is hidden")
            verify(closeRow.description.indexOf("background") >= 0, closeRow.description)

            // Media tray icon stays independently accessible on Windows and Linux.
            if (Qt.platform.os !== "osx") {
                const mediaRow = page.findRow("general", "media-tray")
                verify(mediaRow !== null && mediaRow.visible, "media tray row remains visible")
            }

            // Turn back off: tray icon options come back at once without a restart.
            keyClick(Qt.Key_Space)
            verify(!Preferences.hideTrayIcon)
            verify(!sw.checked)
            verify(trayOptions.visible, "main tray options return immediately")
            verify(closeRow.description.indexOf("background") < 0, closeRow.description)
        }

        function test_search_finds_hide_tray_icon_row() {
            const page = makePage()
            page.searchQuery = "hide tray icon"
            verify(page.searchResults.some((r) => r.section === "general" && r.item === page.findRow("general", "hide-tray-icon")),
                   "Settings search finds the Hide tray icon switch")
        }

        function test_first_close_sheet_wording_follows_hide_tray_icon() {
            let texts = []
            const collect = (item) => {
                if (typeof item.text === "string" && item.text.length > 0)
                    texts.push(item.text)
                for (let i = 0; i < item.children.length; i++)
                    collect(item.children[i])
            }

            Preferences.hideTrayIcon = false
            firstCloseSheet.ask()
            texts = []
            collect(firstCloseSheet)
            verify(texts.some((t) => t.indexOf("in the tray") >= 0), texts.join(" | "))
            firstCloseSheet.close()

            Preferences.hideTrayIcon = true
            firstCloseSheet.ask()
            texts = []
            collect(firstCloseSheet)
            verify(texts.some((t) => t.indexOf("in the background") >= 0), texts.join(" | "))
            firstCloseSheet.close()
        }
    }
}
