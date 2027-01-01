// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The Apps page (#762): opening the phone's apps here, and looking after them
// through Elevated, with a second press before anything is lost.
Item {
    id: root
    width: 960
    height: 700

    AppsPage {
        id: page
        anchors.fill: parent
        active: true
        deviceId: "dev-1"
        deviceName: "Pixel 9"
    }

    AppsSheet { id: sheet }

    TestCase {
        name: "AppsPage"
        when: windowShown

        readonly property var chat: ({ key: "com.example.chat", pkg: "com.example.chat", label: "Chat", icon: "" })
        readonly property var radio: ({ key: "com.example.radio", pkg: "com.example.radio", label: "Radio", icon: "", off: true })
        readonly property var workChat: ({ key: "com.example.chat@10", pkg: "com.example.chat", label: "Chat", icon: "", userId: 10, profileKind: "work" })
        readonly property var services: ({ key: "com.google.android.gms", pkg: "com.google.android.gms", label: "Google Play services", icon: "" })

        // The full list (#762): a preinstalled app without an icon, one removed, one uninstalled with its data kept.
        readonly property var carrier: ({ key: "com.example.carrier", pkg: "com.example.carrier", label: "Carrier", icon: "", system: true, noLauncher: true })
        readonly property var bloat: ({ key: "com.example.bloat", pkg: "com.example.bloat", label: "Bloat", icon: "", system: true, removed: true })
        readonly property var kept: ({ key: "com.example.game", pkg: "com.example.game", label: "Game", icon: "", removed: true })
        readonly property var chatListed: ({ key: "com.example.chat", pkg: "com.example.chat", label: "Chat", icon: "" })

        // What the phone offers: opening apps in windows, looking after them, or both; and the full list.
        function offer(open, manage, all) {
            const states = {}
            states["dev-1:mirroring.app_windows"] = open ? { state: "available" } : { state: "unavailable", reason: "notOnThisDevice" }
            states["dev-1:mirroring.app_manage"] = manage ? { state: "available" } : { state: "unavailable" }
            states["dev-1:mirroring.app_list_all"] = all ? { state: "available" } : { state: "unavailable" }
            states["dev-1:mirroring.app_uninstall"] = manage ? { state: "available" } : { state: "unavailable" }
            AppController.featureStates = states
            AppController.capsRevision++
        }
        function showApps(list) {
            Mirror.apps = JSON.stringify(list)
            Mirror.appsDevice = "dev-1"
            Mirror.appsState = "ready"
        }
        function button(name) {
            const b = findChild(page, name)
            verify(b !== null, name)
            return b
        }
        function shown(name) { return button(name).visible }

        function init() {
            page.visible = true
            page.deviceId = "dev-1"
            Mirror.reset()
            page.actionApp = null
            page.confirming = ""
            page.showAll = false
            page.showHidden = false
            Preferences.hidden = ({})
            Preferences.sharedHidden = null
            Preferences.hideOff = ({})
            Preferences.pins = ({})
            Preferences.sharedPins = null
            button("appsSearch").text = ""
            findChild(page, "appActions").close()
            findChild(page, "appsViewMenu").close()
            offer(true, true)
            showApps([chat, radio, workChat, services])
            wait(0)
        }

        function test_nothingToManageWithoutThePhonesOffer() {
            offer(true, false)
            verify(page.available)
            page.showActions(chat)
            verify(findChild(page, "appActions").opened)
            verify(shown("openButton"))
            verify(shown("pinButton"))
            for (const name of ["infoButton", "forceStopButton", "clearButton", "turnOffButton", "turnOnButton"])
                verify(!shown(name), name)
        }

        // Going on with what an app has open: kept for each app and profile, off until it's turned on.
        function test_continuingWhatsOpenIsKeptForEachApp() {
            page.showActions(chat)
            verify(!shown("continueRow"), "an older phone, or one that can't")
            Mirror.continueOpen = true
            AppController.capsRevision++
            verify(shown("continueRow"))
            const toggle = button("continueToggle")
            compare(toggle.checked, false)
            compare(toggle.label, "Continue what's open on the phone")
            toggle.toggled(true)
            compare(toggle.checked, true)
            compare(Mirror.continuing, ["dev-1/com.example.chat"])
            verify(findChild(page, "appActions").opened, "nothing starts by it")
            compare(Mirror.startedApps.length, 0)

            page.showActions(workChat)
            compare(toggle.checked, false, "the work profile's own")
            page.showActions(chat)
            compare(toggle.checked, true)
            toggle.toggled(false)
            compare(Mirror.continuing, [])

            // An app that doesn't open in a window has none.
            page.showActions(radio)
            verify(!shown("continueRow"))
        }

        // The phone's desktop: only with the setting on, and only a phone that has one.
        function test_theDesktopIsOfferedWhereThePhoneHasOne() {
            const room = button("appsSearch").width
            verify(!shown("openDesktop"))
            Mirror.desktopPhones = ["dev-1"]
            AppController.capsRevision++
            verify(!shown("openDesktop"), "off until it's turned on")
            Preferences.phoneDesktop = true
            try {
                verify(shown("openDesktop"))
                tryVerify(() => button("appsSearch").width < room, 1000, "the search makes room")
                compare(button("openDesktop").label, "Open the desktop of Pixel 9")
                button("openDesktop").clicked()
                compare(Mirror.openedDesktops, ["dev-1"])
                Mirror.desktopPhones = []
                AppController.capsRevision++
                verify(!shown("openDesktop"), "Elevated stopped")
            } finally {
                Preferences.phoneDesktop = false
            }
        }

        function test_infoAndForceStopGoAtOnce() {
            page.showActions(chat)
            verify(shown("infoButton"))
            button("infoButton").clicked()
            compare(Mirror.managed.length, 1)
            compare(Mirror.managed[0].action, "info")
            compare(Mirror.managed[0].pkg, "com.example.chat")
            compare(Mirror.managed[0].device, "dev-1")
            verify(!findChild(page, "appActions").opened)

            page.showActions(chat)
            button("forceStopButton").clicked()
            compare(Mirror.managed.length, 2)
            compare(Mirror.managed[1].action, "force_stop")
        }

        function test_clearingAndTurningOffNeedASecondPress() {
            page.showActions(chat)
            button("clearButton").clicked()
            compare(Mirror.managed.length, 0)
            compare(page.confirming, "clear_data")
            compare(button("clearButton").text, "Clear all of Chat's data")
            verify(findChild(page, "appActions").opened)
            // An app no one else relies on needs no warning.
            verify(!shown("reliedOnWarning"))

            // Pressing another action asks about that one instead.
            button("turnOffButton").clicked()
            compare(Mirror.managed.length, 0)
            compare(page.confirming, "off")
            compare(button("turnOffButton").text, "Turn off Chat")
            compare(button("clearButton").text, "Clear storage")

            button("turnOffButton").clicked()
            compare(Mirror.managed.length, 1)
            compare(Mirror.managed[0].action, "off")
            verify(!findChild(page, "appActions").opened)

            // Reopening the sheet starts over.
            page.showActions(chat)
            compare(page.confirming, "")
            button("clearButton").clicked()
            button("clearButton").clicked()
            compare(Mirror.managed.length, 2)
            compare(Mirror.managed[1].action, "clear_data")
        }

        function test_anAppsMenuClosesWhenThePhoneChanges() {
            page.showActions(chat)
            button("clearButton").clicked()
            compare(page.confirming, "clear_data")
            page.deviceId = "dev-2"
            verify(!findChild(page, "appActions").opened, "it was about the first phone")
            compare(page.confirming, "", "nothing is asked for this one")
            page.deviceId = "dev-1"
            compare(Mirror.managed.length, 0)
        }

        function test_appsOthersRelyOnSayWhyBeforeTheyGo() {
            page.showActions(services)
            verify(!shown("reliedOnWarning"))
            button("turnOffButton").clicked()
            verify(shown("reliedOnWarning"))
            compare(button("reliedOnWarning").text, "Android and other apps may rely on Google Play services.")
            verify(page.othersRelyOn({ pkg: "com.android.vending" }))
            verify(page.othersRelyOn({ pkg: "com.android.chrome" }))
            verify(!page.othersRelyOn({ pkg: "com.example.chat" }))
        }

        function test_aTurnedOffAppOffersTurnOnAndDoesNotOpen() {
            page.activate(radio)
            compare(Mirror.startedApps.length, 0)
            verify(findChild(page, "appActions").opened)
            verify(shown("turnOnButton"))
            verify(shown("infoButton"))
            for (const name of ["openButton", "shortcutButton", "forceStopButton", "turnOffButton"])
                verify(!shown(name), name)
            button("turnOnButton").clicked()
            compare(Mirror.managed.length, 1)
            compare(Mirror.managed[0].action, "on")
            compare(Mirror.managed[0].pkg, "com.example.radio")
        }

        function test_aTapOpensAnAppThatIsOn() {
            page.activate(chat)
            compare(Mirror.startedApps.length, 1)
            compare(Mirror.startedApps[0].app, "com.example.chat")
            verify(!findChild(page, "appActions").opened)
        }

        function test_phonesThatCantOpenAppsInWindowsStillManageThem() {
            // Android Go: no windows, but Elevated looks after the apps.
            offer(false, true)
            verify(page.available)
            // A tap says why it can't open, rather than opening the app's menu (#528).
            const nudges = page.windowsNoteNudges
            page.activate(chat)
            compare(Mirror.startedApps.length, 0)
            verify(!findChild(page, "appActions").opened)
            compare(page.windowsNoteNudges, nudges + 1)
            verify(shown("windowsNote"))
            verify(button("windowsNoteText").text.indexOf("Opening apps in windows isn't supported on this phone.") === 0)
            // Right-click (or a long press) still looks after it.
            page.showActions(chat)
            verify(findChild(page, "appActions").opened)
            for (const name of ["openButton", "pinButton", "shortcutButton"])
                verify(!shown(name), name)
            verify(shown("infoButton"))
            verify(shown("forceStopButton"))
        }

        function test_withElevatedStoppedATapSaysSoInsteadOfTheMenu() {
            // #528: the phone looks after its apps, but windows wait for Elevated.
            const states = {}
            states["dev-1:mirroring.app_windows"] = { state: "locked", action: "raisePower", target: "elevated", minutes: 2 }
            states["dev-1:mirroring.app_manage"] = { state: "available" }
            AppController.featureStates = states
            AppController.capsRevision++
            wait(0)
            verify(page.available)
            verify(!page.canOpen)
            page.activate(chat)
            compare(Mirror.startedApps.length, 0)
            verify(!findChild(page, "appActions").opened)
            verify(shown("windowsNote"))
            // How to get there, a cable and adb included (#1250), is on the chip beside it.
            verify(button("windowsNoteText").text.indexOf("Opening apps in windows needs Elevated on the phone.") === 0)
            // Enter in the search box is a tap on the first match.
            page.activate(page.shown[0])
            verify(!findChild(page, "appActions").opened)
            // A turned-off app still offers turning it on.
            page.activate(radio)
            verify(findChild(page, "appActions").opened)
            verify(shown("turnOnButton"))
        }

        function test_withoutAdbTheNoteLeadsToIt() {
            const states = {}
            states["dev-1:mirroring.app_windows"] = { state: "locked", action: "raisePower", target: "elevated", minutes: 2 }
            states["dev-1:mirroring.app_manage"] = { state: "available" }
            const looks = PhoneInstall.adbLooks
            AppController.featureStates = states
            AppController.capsRevision++
            wait(0)
            compare(PhoneInstall.adbLooks, looks + 1)
            verify(!shown("windowsNoteAdb"), "adb is there")
            PhoneInstall.state = JSON.stringify({ adbMissing: true })
            verify(shown("windowsNoteAdb"))
            verify(button("windowsNoteText").text.indexOf("this PC also needs adb") > 0)
            AppController.highlightTarget = ""
            button("windowsNoteAdb").clicked()
            compare(AppController.highlightTarget, "settings:install_phone")
            // With no apps to look after either, the empty page leads there too.
            states["dev-1:mirroring.app_manage"] = { state: "locked", action: "raisePower", target: "elevated", minutes: 2 }
            AppController.featureStates = Object.assign({}, states)
            AppController.capsRevision++
            wait(0)
            verify(!page.available)
            verify(shown("emptyAction"))
            PhoneInstall.state = "{}"
            verify(!shown("emptyAction"))
        }

        function test_noNoteWhileAppsOpen() {
            verify(page.canOpen)
            verify(!shown("windowsNote"))
        }

        function test_otherProfilesAppsAreLeftAlone() {
            page.showActions(workChat)
            for (const name of ["infoButton", "forceStopButton", "clearButton", "turnOffButton", "uninstallButton"])
                verify(!shown(name), name)
            verify(shown("openButton"))
        }

        function test_withNeitherThePageIsEmptyAndLoadsNothing() {
            offer(false, false)
            verify(!page.available)
            Mirror.loadedApps = []
            page.loadIfNeeded()
            compare(Mirror.loadedApps.length, 0)
        }

        function showAllApps(list) {
            Mirror.allApps = JSON.stringify(list)
            Mirror.allAppsState = "ready"
        }

        function test_systemAppsKeepTheirPlaceAfterTurningOneOff() {
            offer(true, true, true)
            page.showAll = true
            const apps = []
            for (let i = 0; i < 100; ++i)
                apps.push({ pkg: "example." + i, label: "App " + i, icon: "" })
            showAllApps(apps)
            const list = button("allAppsList")
            tryCompare(list, "count", 100)
            list.positionViewAtIndex(50, ListView.Beginning)
            const before = list.contentY
            verify(before > 0)
            apps[50].off = true
            showAllApps(apps)
            list.forceLayout()
            compare(list.contentY, before)
            verify(list.itemAtIndex(50).app.off)
        }

        function test_systemAppsWaitForThePhonesOffer() {
            verify(!shown("systemAppsChip"))
            page.showAll = true
            verify(!page.listingAll)
            compare(Mirror.loadedAllApps.length, 0)
            // Without the full list, uninstalling has no keep-data choice and nothing to remove.
            page.showActions(chat)
            button("uninstallButton").clicked()
            verify(!shown("keepDataRow"))
            verify(!shown("removeButton"))
        }

        function test_systemAppsListEveryAppAndLoadOnlyWhenAsked() {
            offer(true, true, true)
            wait(0)
            verify(shown("systemAppsChip"))
            compare(Mirror.loadedAllApps.length, 0)
            button("systemAppsChip").clicked()
            verify(page.listingAll)
            compare(Mirror.loadedAllApps, ["dev-1"])
            showAllApps([bloat, carrier, chatListed, kept])
            wait(0)
            verify(shown("allAppsList"))
            compare(page.shown.length, 4)
            // Off again: the usual grid.
            button("systemAppsChip").clicked()
            verify(!page.listingAll)
            compare(page.shown.length, 4)
            verify(!shown("allAppsList"))
        }

        function test_appsWithoutAnIconDontOpenButOfferTheirActions() {
            offer(true, true, true)
            page.showAll = true
            showAllApps([bloat, carrier, chatListed, kept])
            wait(0)
            page.activate(carrier)
            compare(Mirror.startedApps.length, 0)
            verify(findChild(page, "appActions").opened)
            for (const name of ["openButton", "pinButton", "uninstallButton", "restoreButton"])
                verify(!shown(name), name)
            for (const name of ["infoButton", "forceStopButton", "clearButton", "turnOffButton", "removeButton"])
                verify(shown(name), name)
            // An app with an icon still opens from the list.
            page.activate(chatListed)
            compare(Mirror.startedApps.length, 1)
        }

        function test_removingAPreinstalledAppNeedsASecondPressAndCanKeepItsData() {
            offer(true, true, true)
            page.showAll = true
            showAllApps([bloat, carrier, chatListed, kept])
            wait(0)
            page.showActions(carrier)
            verify(!shown("keepDataRow"))
            button("removeButton").clicked()
            compare(Mirror.managed.length, 0)
            compare(button("removeButton").text, "Remove Carrier from Pixel 9")
            verify(shown("keepDataRow"))
            button("removeButton").clicked()
            compare(Mirror.managed.length, 1)
            compare(Mirror.managed[0].action, "remove")
            compare(Mirror.managed[0].pkg, "com.example.carrier")

            page.showActions(carrier)
            compare(page.keepData, false)
            button("removeButton").clicked()
            page.keepData = true
            button("removeButton").clicked()
            compare(Mirror.managed.length, 2)
            compare(Mirror.managed[1].action, "remove_keep_data")
        }

        function test_aRemovedAppOffersRestoreAndNothingElse() {
            offer(true, true, true)
            page.showAll = true
            showAllApps([bloat, carrier, chatListed, kept])
            wait(0)
            page.activate(bloat)
            verify(shown("removedNote"))
            verify(shown("restoreButton"))
            for (const name of ["openButton", "infoButton", "forceStopButton", "clearButton", "turnOffButton", "turnOnButton", "removeButton", "uninstallButton"])
                verify(!shown(name), name)
            button("restoreButton").clicked()
            compare(Mirror.managed.length, 1)
            compare(Mirror.managed[0].action, "restore")

            // Uninstalled with its data kept: it comes back by installing it again, not from here.
            page.activate(kept)
            verify(shown("removedNote"))
            verify(!shown("restoreButton"))
            compare(button("removedNote").text, "Uninstalled, but its data is still on the phone.")
        }

        function test_uninstallingCanKeepTheAppsData() {
            offer(true, true, true)
            wait(0)
            page.showActions(chat)
            button("uninstallButton").clicked()
            verify(shown("keepDataRow"))
            page.keepData = true
            button("uninstallButton").clicked()
            compare(Mirror.uninstalled.length, 0)
            compare(Mirror.managed.length, 1)
            compare(Mirror.managed[0].action, "remove_keep_data")
            compare(Mirror.managed[0].pkg, "com.example.chat")

            // Both choices use the same per-user action on phones that offer it.
            page.showActions(chat)
            button("uninstallButton").clicked()
            button("uninstallButton").clicked()
            compare(Mirror.uninstalled.length, 0)
            compare(Mirror.managed[1].action, "remove")

            offer(true, true, false)
            wait(0)
            page.showActions(chat)
            button("uninstallButton").clicked()
            button("uninstallButton").clicked()
            compare(Mirror.uninstalled, ["com.example.chat"])
        }

        function test_preinstalledAppsAreRemovedNotUninstalled() {
            offer(true, true, true)
            showAllApps([bloat, carrier, chatListed, kept])
            wait(0)
            // In the usual grid too, once the full list says it came with the phone.
            page.showActions({ key: "com.example.carrier", pkg: "com.example.carrier", label: "Carrier", icon: "" })
            verify(!shown("uninstallButton"))
            verify(shown("removeButton"))
        }

        function test_droppedAppsGoToThePhonesInstaller() {
            verify(page.installDropped(["file:///C:/Downloads/Radio.APK", "file:///C:/Downloads/notes.txt"]))
            compare(Mirror.installs.length, 1)
            compare(Mirror.installs[0].device, "dev-1")
            compare(Mirror.installs[0].urls.length, 2)
            // Without an app in it, the drop is left alone.
            verify(!page.installDropped(["file:///C:/Downloads/notes.txt"]))
            verify(!page.hasApk(["file:///C:/Downloads/radio.apk.txt"]))
            compare(Mirror.installs.length, 1)
        }

        function listedKeys() { return page.shown.map(a => page.appKey(a)) }

        // Turned-off apps are shown until the user leaves them out (#1606),
        // for this phone only, and an app without the flag (an older phone) is on.
        function test_turnedOffAppsAreShownUntilLeftOut() {
            verify(listedKeys().indexOf("com.example.radio") >= 0)
            verify(!page.hideOff)
            const menuButton = button("appsViewMenuButton")
            menuButton.clicked()
            const menu = findChild(page, "appsViewMenu")
            verify(menu.opened)
            compare(menu.entries[0].key, "off")
            verify(menu.entries[0].checked)
            menu.chosen("off")
            verify(page.hideOff)
            compare(listedKeys().indexOf("com.example.radio"), -1)
            verify(listedKeys().indexOf("com.example.chat") >= 0)
            verify(!Preferences.hideOffApps("dev-2"))
            compare(page.viewEntries()[0].checked, false)
            page.pickView("off")
            verify(listedKeys().indexOf("com.example.radio") >= 0)
        }

        // Hiding an app takes it off the page, Pinned included; Show hidden
        // apps brings it back, marked, to show it on the page again (#1606).
        function test_hiddenAppsLeaveThePageAndComeBack() {
            Preferences.setAppPinned("dev-1", "com.example.chat", true)
            compare(page.pinned.length, 1)
            page.showActions(chat)
            verify(shown("hideButton"))
            compare(button("hideButton").text, "Hide from this page")
            button("hideButton").clicked()
            verify(!findChild(page, "appActions").opened)
            compare(JSON.parse(Preferences.hiddenApps("dev-1")), ["com.example.chat"])
            compare(listedKeys().indexOf("com.example.chat"), -1)
            // The work profile's Chat is another app.
            verify(listedKeys().indexOf("com.example.chat@10") >= 0)
            compare(page.pinned.length, 0)
            compare(page.hiddenCount, 1)
            compare(page.viewEntries()[1].label, "Show hidden apps (1)")
            verify(page.viewEntries()[1].enabled)

            page.pickView("hidden")
            verify(page.showHidden)
            verify(listedKeys().indexOf("com.example.chat") >= 0)
            page.showActions(chat)
            compare(button("hideButton").text, "Show on this page")
            button("hideButton").clicked()
            compare(JSON.parse(Preferences.hiddenApps("dev-1")), [])
            // Nothing hidden any more: the page lists as before.
            verify(!page.showHidden)
            compare(page.viewEntries()[1].enabled, false)
        }

        // ---- Opening at the top (#1627) ----

        function manyApps(device) {
            const list = []
            for (let i = 0; i < 80; ++i)
                list.push({ key: device + ".app" + i, pkg: device + ".app" + i, label: "App " + i, icon: "" })
            return list
        }
        // The page's apps as they come in: nothing yet, then the list, pins and recent apps.
        function loadPage(device, recentLater) {
            const list = manyApps(device)
            Preferences.setAppPinned(device, list[3].key, true)
            Preferences.setAppPinned(device, list[7].key, true)
            Mirror.apps = JSON.stringify(list)
            Mirror.appsDevice = device
            Mirror.appsState = "ready"
            if (!recentLater)
                Mirror.recentApps = JSON.stringify([list[1], list[2]])
            return list
        }
        function grid() {
            const g = findChild(page, "appsGrid")
            verify(g !== null, "appsGrid")
            return g
        }
        // The pinned and recent rows are on show, above All apps.
        function settle(g) {
            if (g.headerItem)
                waitForItemPolished(g.headerItem)
            g.forceLayout()
            wait(0)
        }
        function verifyAtTop(g, why) {
            settle(g)
            verify(g.visible, why)
            verify(g.headerItem.height > 0, why + ": header shown")
            compare(g.contentY, g.originY, why + ": at the top")
            compare(g.headerItem.y, g.contentY, why + ": header at the top of the view")
        }

        function test_opensAtTheTopWithPinnedAndRecent() {
            Mirror.reset()
            wait(0)
            loadPage("dev-1", false)
            verifyAtTop(grid(), "first load")
        }

        // ---- Putting pinned apps in order (#1623) ----

        // Four apps pinned, one of them hidden from the page.
        function pinFour() {
            const list = manyApps("dev-1")
            for (const i of [0, 1, 2, 3])
                Preferences.setAppPinned("dev-1", list[i].key, true)
            Preferences.setAppHidden("dev-1", list[1].key, true)
            showApps(list)
            settle(grid())
            tryCompare(findChild(page, "pinnedApps"), "count", 3)
        }
        function pinOrder() { return Preferences.pins["dev-1"].map(k => k.replace("dev-1.app", "")).join("") }
        function pin(i) {
            const p = findChild(page, "pinnedApp_" + i)
            verify(p !== null, "pinnedApp_" + i)
            return p
        }

        function test_pinnedAppsMoveFromTheirMenu() {
            pinFour()
            page.showActions(page.pinned[0])
            verify(shown("moveRow"))
            verify(!button("moveLeftButton").enabled, "already first")
            verify(button("moveRightButton").enabled)
            button("moveRightButton").clicked()
            verify(!findChild(page, "appActions").opened)
            // Past the next one on show; the hidden one keeps its place.
            tryVerify(() => pinOrder() === "1203")
            page.showActions(page.pinned[2])
            verify(!button("moveRightButton").enabled, "already last")
            button("moveLeftButton").clicked()
            tryVerify(() => pinOrder() === "1230")
        }

        function test_onlyPinnedAppsOnShowOfferToMove() {
            pinFour()
            page.showActions(page.apps[10])
            verify(!shown("moveRow"), "not pinned")
            findChild(page, "appActions").close()
            // One pin has nowhere to go.
            Preferences.pins = { "dev-1": ["dev-1.app0"] }
            Preferences.pinsRevision++
            page.showActions(page.apps[0])
            verify(!shown("moveRow"), "the only pin")
        }

        // The phone's whole screen gets a shortcut where apps do (#1829).
        function test_thePhonesScreenGetsAShortcutToo() {
            const entry = () => page.viewEntries().find(e => e.key === "screen")
            verify(!entry(), "not where apps get none")
            Mirror.appShortcuts = true
            verify(entry())
            compare(entry().checked, false)
            page.pickView("screen")
            compare(Mirror.shortcuts, ["dev-1/#screen"])
            compare(entry().checked, true)
            page.pickView("screen")
            compare(Mirror.shortcuts, [])
            Mirror.appShortcuts = false
        }

        // A group of apps that open with one click (#1085).
        function test_aGroupIsMadeOpenedAndDeleted() {
            offer(true, true)
            showApps([chat, workChat, services, radio])
            Preferences.groups = []
            Preferences.pinsRevision++
            verify(!findChild(page, "appGroupsRow").visible, "nothing until there is one")
            page.pickView("newGroup")
            const sheet = findChild(page, "appGroupSheet")
            verify(sheet.opened)
            const save = findChild(sheet, "groupSave")
            verify(!save.enabled)
            compare(sheet.apps.map(a => a.key), [chat.key, workChat.key, services.key], "not one that's off")
            sheet.toggle(services.key)
            verify(!save.enabled, "it needs a name")
            findChild(sheet, "groupName").forceActiveFocus()
            for (const letter of "Work")
                keyClick(letter)
            compare(sheet.name, "Work")
            sheet.toggle(chat.key)
            sheet.toggle(workChat.key)
            sheet.toggle(chat.key)
            verify(save.enabled)
            save.clicked()
            verify(!sheet.opened)
            compare(Preferences.groups, [{ id: "g1", device: "dev-1", name: "Work", apps: [services.key, workChat.key] }])

            const card = findChild(page, "appGroup_g1")
            verify(card && card.visible)
            Mirror.openedGroups = []
            tryCompare(sheet, "visible", false)
            mouseClick(card, 20, card.height / 2)
            compare(Mirror.openedGroups, ["g1"])
            card.forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(Mirror.openedGroups, ["g1", "g1"])
            compare(Mirror.startedApps, [], "the group opens them, not the page")

            // Each phone has its own.
            page.deviceId = "dev-2"
            compare(page.appGroups, [])
            page.deviceId = "dev-1"

            findChild(page, "editAppGroup_g1").clicked()
            verify(sheet.opened)
            compare(sheet.chosen, [services.key, workChat.key])
            const remove = findChild(sheet, "groupDelete")
            remove.clicked()
            compare(Preferences.groups.length, 1, "asked first")
            remove.clicked()
            compare(Preferences.groups, [])
            verify(!sheet.opened)
        }

        function test_aGroupHoldsNoMoreThanThePhoneOpens() {
            offer(true, true)
            const many = []
            for (let i = 0; i < 12; i++)
                many.push({ key: "com.example.a" + i, pkg: "com.example.a" + i, label: "App " + i, icon: "" })
            showApps(many)
            const sheet = findChild(page, "appGroupSheet")
            // One the phone hasn't any more is there to take out.
            sheet.openFor({ id: "g9", device: "dev-1", name: "Old", apps: ["com.gone"] })
            compare(sheet.apps[0].key, "com.gone")
            for (const app of many)
                sheet.toggle(app.key)
            compare(sheet.chosen.length, sheet.most)
            sheet.toggle("com.gone")
            compare(sheet.chosen.length, sheet.most - 1)
            sheet.close()
        }

        // The More menu's other switch shares the pins and their order with
        // every phone (#1628); the app's menu says so.
        function test_pinningAppsOnAllPhones() {
            const list = [chat, services, workChat]
            showApps(list)
            Preferences.setAppPinned("dev-1", "com.example.chat", true)
            Preferences.setAppPinned("dev-2", "com.example.tabletonly", true)
            Preferences.setAppPinned("dev-2", "com.google.android.gms", true)
            verify(!page.pinsEverywhere)
            button("appsViewMenuButton").clicked()
            const menu = findChild(page, "appsViewMenu")
            compare(menu.entries[3].key, "pinsEverywhere")
            compare(menu.entries[3].checked, false)
            menu.chosen("pinsEverywhere")
            verify(page.pinsEverywhere)
            compare(page.viewEntries()[3].checked, true)
            // One this phone doesn't have is left out here, and kept.
            compare(page.pinned.map(a => page.appKey(a)), ["com.example.chat", "com.google.android.gms"])
            compare(JSON.parse(Preferences.pinnedApps("dev-1")).length, 3)

            // A pin and a move go to every phone.
            page.showActions(workChat)
            compare(button("pinButton").text, "Pin on all phones")
            button("pinButton").clicked()
            page.movePinned(1, 0, false)
            tryVerify(() => page.appKey(page.pinned[0]) === "com.google.android.gms")
            compare(JSON.parse(Preferences.pinnedApps("dev-2")),
                ["com.google.android.gms", "com.example.chat", "com.example.tabletonly", "com.example.chat@10"])

            // Off again: every phone keeps its pins, and goes its own way.
            page.pickView("pinsEverywhere")
            verify(!page.pinsEverywhere)
            compare(page.pinned.length, 3)
            page.showActions(chat)
            compare(button("pinButton").text, "Unpin")
            button("pinButton").clicked()
            compare(page.pinned.length, 2)
            verify(JSON.parse(Preferences.pinnedApps("dev-2")).indexOf("com.example.chat") >= 0)
        }

        function test_pinnedAppsMoveWithTheKeyboardAndKeepFocus() {
            pinFour()
            pin(0).forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Left, Qt.ControlModifier | Qt.ShiftModifier)
            wait(20)
            compare(pinOrder(), "0123", "nowhere to go")
            pin(0).forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Right, Qt.ControlModifier | Qt.ShiftModifier)
            tryVerify(() => pinOrder() === "1203")
            tryVerify(() => pin(1).activeFocus)
            keyClick(Qt.Key_Right, Qt.ControlModifier | Qt.ShiftModifier)
            tryVerify(() => pinOrder() === "1230")
            tryVerify(() => pin(2).activeFocus)
            compare(Mirror.startedApps.length, 0)
        }

        function test_draggingAPinnedAppMovesItAndDoesNotOpenIt() {
            pinFour()
            const row = findChild(page, "pinnedApps")
            const w = pin(0).width
            const y = pin(0).height / 2
            mousePress(row, w / 2, y)
            mouseMove(row, w / 2 + 20, y, -1, Qt.LeftButton)
            tryCompare(row, "dragFrom", 0)
            mouseMove(row, w * 2.5, y, -1, Qt.LeftButton)
            compare(row.dragTo, 2)
            compare(pinOrder(), "0123", "nothing is saved until it's let go")
            mouseRelease(row, w * 2.5, y)
            tryVerify(() => pinOrder() === "1230")
            compare(row.dragFrom, -1)
            compare(Mirror.startedApps.length, 0)
        }

        function test_aDragLetGoElsewhereMovesNothing() {
            pinFour()
            const row = findChild(page, "pinnedApps")
            const w = pin(0).width
            const y = pin(0).height / 2
            mousePress(row, w / 2, y)
            mouseMove(row, w / 2 + 20, y, -1, Qt.LeftButton)
            tryCompare(row, "dragFrom", 0)
            mouseMove(row, w * 2.5, row.height + 200, -1, Qt.LeftButton)
            mouseRelease(row, w * 2.5, row.height + 200)
            compare(row.dragFrom, -1)
            wait(20)
            compare(pinOrder(), "0123")
            compare(Mirror.startedApps.length, 0)
        }

        function test_pinnedAppsMakeRoomAcrossRows() {
            pinFour()
            const row = findChild(page, "pinnedApps")
            compare([0, 1, 2, 3].map(i => row.slotDuringDrag(i, 0, 2)), [0, 0, 1, 3])
            compare([0, 1, 2, 3].map(i => row.slotDuringDrag(i, 3, 1)), [0, 2, 3, 3])
            // Past the last one is the last one; above the first is the first.
            compare(row.dropIndex(10000, 0), 2)
            compare(row.dropIndex(0, 10000), 2)
            compare(row.dropIndex(-500, -500), 0)
        }

        // Recent apps arriving after the grid is laid out don't push the pinned row out of view.
        function test_staysAtTheTopWhenTheRowsFillInLater() {
            Mirror.reset()
            wait(0)
            const list = loadPage("dev-1", true)
            const g = grid()
            settle(g)
            Mirror.recentApps = JSON.stringify([list[1], list[2]])
            verifyAtTop(g, "recent came later")
        }

        // Going to another page and back (the page is hidden meanwhile) keeps it at the top.
        function test_staysAtTheTopAfterLeavingAndComingBack() {
            loadPage("dev-1", false)
            const g = grid()
            verifyAtTop(g, "before leaving")
            page.active = false
            page.visible = false
            wait(0)
            g.forceLayout()
            page.visible = true
            page.active = true
            verifyAtTop(g, "came back")
        }

        // Switching phones opens the other phone's apps at the top.
        function test_anotherPhoneOpensAtTheTop() {
            const states = Object.assign({}, AppController.featureStates)
            states["dev-2:mirroring.app_windows"] = { state: "available" }
            AppController.featureStates = states
            AppController.capsRevision++
            loadPage("dev-1", false)
            const g = grid()
            verifyAtTop(g, "first phone")
            page.deviceId = "dev-2"
            wait(0)
            loadPage("dev-2", false)
            verifyAtTop(g, "second phone")
            page.deviceId = "dev-1"
            wait(0)
            loadPage("dev-1", false)
            verifyAtTop(g, "back to the first phone")
        }

        // Scrolled down, the rows changing above leave the view where the user put it.
        function test_scrolledDownTheViewStays() {
            const list = loadPage("dev-1", true)
            const g = grid()
            verifyAtTop(g, "loaded")
            const headerBefore = g.headerItem.height
            g.contentY = g.originY + 900
            wait(0)
            const item = g.itemAtIndex(40)
            verify(item !== null)
            const before = item.y - g.contentY
            Mirror.recentApps = JSON.stringify([list[1]])
            tryVerify(() => g.headerItem.height > headerBefore)
            settle(g)
            verify(g.contentY > g.originY + 500)
            compare(g.itemAtIndex(40).y - g.contentY, before)
        }

        // ---- Hidden and turned-off apps in groups of their own (#1745) ----

        function group(name) {
            const g = findChild(page, name)
            verify(g !== null, name)
            return g
        }
        function keysOf(section) { return page.sections[section].apps.map(a => page.appKey(a)) }
        function sectionKeys() { return page.sections.map(s => s.key) }

        function test_hiddenAndTurnedOffAppsFollowAllApps() {
            // One that's hidden, one that's turned off, and one that's both.
            const oldRadio = { key: "com.example.oldradio", pkg: "com.example.oldradio", label: "Old radio", icon: "", off: true }
            showApps([chat, radio, oldRadio, workChat, services])
            Preferences.setAppHidden("dev-1", "com.example.chat", true)
            Preferences.setAppHidden("dev-1", "com.example.oldradio", true)
            const g = grid()
            settle(g)
            // Hidden ones not shown: only the turned-off group is there.
            compare(sectionKeys(), ["", "off"])
            compare(keysOf(0), ["com.example.chat@10", "com.google.android.gms"])
            compare(keysOf(1), ["com.example.radio"])
            compare(g.count, 2)
            verify(!group("hiddenGroup").visible)
            compare(group("hiddenGroup").height, 0)
            verify(group("offGroup").visible)

            page.pickView("hidden")
            settle(g)
            compare(sectionKeys(), ["", "hidden", "off"])
            compare(g.count, 2)
            // Hidden and turned off shows once, with the turned-off ones (#1770).
            compare(keysOf(1), ["com.example.chat"])
            compare(keysOf(2), ["com.example.radio", "com.example.oldradio"])
            const groups = group("appGroups")
            const hidden = group("hiddenGroup")
            const off = group("offGroup")
            verify(hidden.visible)
            // Right after the grid's row, one below the other, in the room the grid keeps.
            compare(groups.y, g.headerItem.height + g.cellHeight + g.originY - g.contentY)
            compare(off.y, hidden.height)
            compare(g.footerItem.height, hidden.height + off.height)
            compare(hidden.cellAt(0).app.key, "com.example.chat")
            compare(off.cellAt(1).app.key, "com.example.oldradio")

            // The groups' apps have the same menu.
            page.showActions(hidden.cellAt(0).app)
            compare(button("hideButton").text, "Show on this page")
            button("hideButton").clicked()
            settle(g)
            compare(keysOf(0), ["com.example.chat", "com.example.chat@10", "com.google.android.gms"])
            compare(sectionKeys(), ["", "off"])
            compare(keysOf(1), ["com.example.radio", "com.example.oldradio"])

            // Turned on again, it's still hidden.
            showApps([chat, radio, Object.assign({}, oldRadio, { off: false }), workChat, services])
            settle(g)
            compare(sectionKeys(), ["", "hidden", "off"])
            compare(keysOf(1), ["com.example.oldradio"])
            compare(keysOf(2), ["com.example.radio"])
        }

        function test_withNothingHiddenOrTurnedOffThereAreNoGroups() {
            showApps([chat, workChat, services])
            const g = grid()
            settle(g)
            compare(sectionKeys(), [""])
            compare(group("appGroups").height, 0)
            compare(g.footerItem.height, 0)
            // Turned-off apps left out: no group for them either.
            showApps([chat, radio])
            compare(sectionKeys(), ["", "off"])
            page.pickView("off")
            compare(sectionKeys(), [""])
        }

        function test_turningAnAppOffMovesItAndKeepsTheView() {
            const list = manyApps("dev-1")
            showApps(list)
            const g = grid()
            settle(g)
            g.contentY = g.originY + 400
            wait(0)
            const before = g.contentY
            const at = g.itemAtIndex(40).y - g.contentY
            // The last app, below what's in view.
            list[79].off = true
            showApps(list)
            settle(g)
            compare(g.count, 79)
            compare(keysOf(1), ["dev-1.app79"])
            compare(g.contentY, before)
            compare(g.itemAtIndex(40).y - g.contentY, at)
            list[79].off = false
            showApps(list)
            settle(g)
            compare(sectionKeys(), [""])
            compare(g.count, 80)
            compare(g.contentY, before)
        }

        function test_searchFindsAppsInTheGroups() {
            Preferences.setAppHidden("dev-1", "com.example.chat", true)
            page.pickView("hidden")
            // Only turned-off apps match: the grid lists them, under their heading.
            showApps([radio, workChat, services])
            button("appsSearch").text = "Radio"
            const g = grid()
            settle(g)
            compare(sectionKeys(), ["off"])
            compare(listedKeys(), ["com.example.radio"])
            compare(g.count, 1)
            compare(group("appGroups").height, 0)
            verify(g.headerItem.height > 0)
            compare(findChild(g.headerItem, "leadHeading").text, "Turned off")
            button("appsSearch").text = ""
            settle(g)
            compare(findChild(g.headerItem, "leadHeading").text, "All apps")
        }

        function test_theGroupsBuildOnlyWhatIsNearTheView() {
            const list = manyApps("dev-1")
            for (const a of list)
                a.off = true
            showApps([chat].concat(list))
            const g = grid()
            settle(g)
            const off = group("offGroup")
            compare(off.apps.length, 80)
            const slots = []
            for (let i = 0; i < off.children.length; ++i) {
                if (off.children[i].json !== undefined)
                    slots.push(off.children[i])
            }
            compare(slots.length, 80)
            verify(slots[0].active)
            verify(!slots[79].active)
            // The last one is built, and in view, once it's asked for.
            const last = off.cellAt(79)
            verify(last !== null)
            verify(slots[79].active)
            verify(g.contentY > g.originY)
            fuzzyCompare(slots[79].inView + slots[79].height, g.height, 1)
        }

        function test_tabGoesFromTheGridIntoTheGroups() {
            Preferences.setAppHidden("dev-1", "com.example.chat", true)
            page.pickView("hidden")
            const g = grid()
            settle(g)
            compare(sectionKeys(), ["", "hidden", "off"])
            const lastUsual = g.itemAtIndex(g.count - 1)
            lastUsual.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Tab)
            verify(group("hiddenGroup").cellAt(0).activeFocus)
            keyClick(Qt.Key_Tab)
            verify(group("offGroup").cellAt(0).activeFocus)
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            verify(group("hiddenGroup").cellAt(0).activeFocus)
            keyClick(Qt.Key_Backtab, Qt.ShiftModifier)
            verify(lastUsual.activeFocus)
        }

        // System apps is one list, with no groups.
        function test_systemAppsStayOneList() {
            offer(true, true, true)
            Preferences.setAppHidden("dev-1", "com.example.chat", true)
            page.showAll = true
            showAllApps([bloat, radio, chatListed])
            compare(sectionKeys(), [""])
            compare(listedKeys(), ["com.example.bloat", "com.example.radio", "com.example.chat"])
            compare(group("appGroups").height, 0)
        }

        // Hidden apps are kept for each phone, and System apps lists them all.
        function test_hiddenAppsAreKeptForEachPhone() {
            Preferences.setAppHidden("dev-2", "com.example.chat", true)
            verify(listedKeys().indexOf("com.example.chat") >= 0)
            Preferences.setAppHidden("dev-1", "com.example.chat", true)
            compare(listedKeys().indexOf("com.example.chat"), -1)
            offer(true, true, true)
            Mirror.allApps = JSON.stringify([chatListed, carrier])
            page.showAll = true
            verify(listedKeys().indexOf("com.example.chat") >= 0)
            page.showActions(chatListed)
            verify(!shown("hideButton"))
        }

        // The More menu's switch hides and shows an app on every phone (#1628);
        // the app's menu says so.
        function test_hidingAppsOnAllPhones() {
            Preferences.setAppHidden("dev-1", "com.google.android.gms", true)
            Preferences.setAppHidden("dev-2", "com.example.radio", true)
            verify(!page.hidesEverywhere)
            button("appsViewMenuButton").clicked()
            const menu = findChild(page, "appsViewMenu")
            compare(menu.entries[2].key, "everywhere")
            compare(menu.entries[2].checked, false)
            menu.chosen("everywhere")
            verify(page.hidesEverywhere)
            compare(page.viewEntries()[2].checked, true)
            // What either phone hid is hidden on both.
            compare(page.hiddenCount, 2)
            compare(listedKeys().indexOf("com.example.radio"), -1)

            page.showActions(chat)
            compare(button("hideButton").text, "Hide on all phones")
            button("hideButton").clicked()
            verify(JSON.parse(Preferences.hiddenApps("dev-2")).indexOf("com.example.chat") >= 0)
            // The work profile's Chat is another app here too.
            verify(listedKeys().indexOf("com.example.chat@10") >= 0)

            page.pickView("hidden")
            page.showActions(radio)
            compare(button("hideButton").text, "Show on all phones")
            button("hideButton").clicked()
            compare(JSON.parse(Preferences.hiddenApps("dev-2")).indexOf("com.example.radio"), -1)

            // Off again: nothing comes back, and each phone goes its own way.
            page.pickView("everywhere")
            verify(!page.hidesEverywhere)
            compare(page.hiddenCount, 2)
            page.showActions(chat)
            compare(button("hideButton").text, "Show on this page")
            button("hideButton").clicked()
            compare(page.hiddenCount, 1)
            verify(JSON.parse(Preferences.hiddenApps("dev-2")).indexOf("com.example.chat") >= 0)
        }

        // ---- Sharper icons (#1789) ----

        // A one-pixel red picture and a one-pixel blue one.
        readonly property string lowPng: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP4z8DwHwAFAAH/VscvDQAAAABJRU5ErkJggg=="
        readonly property string sharpPng: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNgYPj/HwADAgH/OSkZvgAAAABJRU5ErkJggg=="

        function part(cell, name) {
            const item = findChild(cell, name)
            verify(item !== null, name)
            return item
        }
        function asked(key) { return Mirror.neededIcons.indexOf(key) >= 0 }

        function test_everyAppOnShowAsksForItsSharperIcon() {
            Mirror.reset()
            wait(0)
            Preferences.setAppPinned("dev-1", "com.example.radio", true)
            Mirror.recentApps = JSON.stringify([workChat])
            showApps([chat, radio, workChat, services])
            settle(grid())
            // Grid, turned-off group, pinned and recent; a work app by its own key.
            for (const key of ["com.example.chat", "com.example.radio", "com.example.chat@10", "com.google.android.gms"])
                tryVerify(() => asked(key), 1000, key)

            offer(true, true, true)
            Mirror.neededIcons = []
            page.showAll = true
            // One no row has had: a pooled row that kept its app has asked already.
            showAllApps([{ key: "com.example.fresh", pkg: "com.example.fresh", label: "Fresh", icon: "" }])
            tryVerify(() => asked("com.example.fresh"))
        }

        function test_aSharperIconArrivingLeavesTheCellsAsTheyAre() {
            Preferences.setAppPinned("dev-1", "com.example.chat", true)
            showApps([Object.assign({}, chat, { icon: lowPng }), radio])
            settle(grid())
            const cell = findChild(page, "pinnedApp_0")
            verify(cell !== null)
            const low = part(cell, "baseIcon")
            const sharp = part(cell, "sharpIcon")
            tryCompare(low, "status", Image.Ready)
            verify(low.visible)
            verify(!sharp.visible)
            verify(!part(cell, "iconInitial").visible)

            const before = Mirror.apps
            Mirror.appIcons = JSON.stringify({ "com.example.chat": sharpPng })
            tryCompare(sharp, "status", Image.Ready)
            verify(sharp.visible)
            verify(!low.visible)
            compare(Mirror.apps, before)
            compare(findChild(page, "pinnedApp_0"), cell)

            // Another phone's icons aren't this one's.
            Mirror.appsDevice = "dev-2"
            compare(Object.keys(page.hdIcons).length, 0)
        }

        function test_aBrokenSharperIconKeepsWhatThereIs() {
            Preferences.setAppPinned("dev-1", "com.example.chat", true)
            Preferences.setAppPinned("dev-1", "com.google.android.gms", true)
            Mirror.appIcons = JSON.stringify({
                "com.example.chat": "file:///nowhere/chat.png",
                "com.google.android.gms": "file:///nowhere/gms.png"
            })
            showApps([Object.assign({}, chat, { icon: lowPng }), services])
            settle(grid())
            const withBase = findChild(page, "pinnedApp_0")
            const without = findChild(page, "pinnedApp_1")
            verify(withBase !== null && without !== null)
            tryCompare(part(withBase, "sharpIcon"), "status", Image.Error)
            tryCompare(part(withBase, "baseIcon"), "status", Image.Ready)
            verify(part(withBase, "baseIcon").visible)
            verify(!part(withBase, "iconInitial").visible)
            tryCompare(part(without, "sharpIcon"), "status", Image.Error)
            verify(part(without, "iconInitial").visible)

            // Not JSON: the pictures the list came with.
            Mirror.appIcons = "not json"
            compare(Object.keys(page.hdIcons).length, 0)
            tryCompare(part(withBase, "sharpIcon"), "status", Image.Null)
        }

        function test_aReusedCellNeverShowsTheLastAppsIcon() {
            offer(true, true, true)
            page.showAll = true
            Mirror.appIcons = JSON.stringify({ "com.example.chat": sharpPng })
            showAllApps([chatListed])
            const list = button("allAppsList")
            tryCompare(list, "count", 1)
            list.forceLayout()
            const row = list.itemAtIndex(0)
            const sharp = part(row, "sharpIcon")
            tryCompare(sharp, "status", Image.Ready)

            // Another app takes the list's row: the last one's icon goes with it.
            Mirror.neededIcons = []
            showAllApps([{ key: "com.example.next", pkg: "com.example.next", label: "Next", icon: "" }])
            list.forceLayout()
            tryVerify(() => asked("com.example.next"))
            const next = list.itemAtIndex(0)
            compare(next.app.key, "com.example.next")
            compare(part(next, "sharpIcon").source.toString(), "")
            verify(!part(next, "sharpIcon").visible)
            verify(part(next, "iconInitial").visible)
        }

        function test_theSheetShowsSharperIconsToo() {
            Mirror.recentApps = JSON.stringify([chat])
            sheet.openFor("dev-1", "Pixel 9")
            tryVerify(() => asked("com.example.chat"))
            tryVerify(() => asked("com.example.radio"))
            Mirror.appIcons = JSON.stringify({ "com.example.chat": sharpPng })
            compare(sheet.hdIcons["com.example.chat"], sharpPng)
            sheet.close()
        }
    }
}
