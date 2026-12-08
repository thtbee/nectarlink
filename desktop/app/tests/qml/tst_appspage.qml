// SPDX-License-Identifier: GPL-3.0-or-later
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

    TestCase {
        name: "AppsPage"
        when: windowShown

        readonly property var chat: ({ key: "com.example.chat", pkg: "com.example.chat", label: "Chat", icon: "" })
        readonly property var radio: ({ key: "com.example.radio", pkg: "com.example.radio", label: "Radio", icon: "", off: true })
        readonly property var workChat: ({ key: "com.example.chat@10", pkg: "com.example.chat", label: "Chat", icon: "", userId: 10, profileKind: "work" })
        readonly property var services: ({ key: "com.google.android.gms", pkg: "com.google.android.gms", label: "Google Play services", icon: "" })

        // What the phone offers: opening apps in windows, looking after them, or both.
        function offer(open, manage) {
            const states = {}
            states["dev-1:mirroring.app_windows"] = open ? { state: "available" } : { state: "unavailable", reason: "notOnThisDevice" }
            states["dev-1:mirroring.app_manage"] = manage ? { state: "available" } : { state: "unavailable" }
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
            Mirror.reset()
            page.actionApp = null
            page.confirming = ""
            findChild(page, "appActions").close()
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
            verify(button("windowsNoteText").text.indexOf("Opening apps in windows needs Elevated running on the phone.") === 0)
            // #1250: a cable starts Elevated only with adb on the PC, and the note says where to get it.
            verify(button("windowsNoteText").text.indexOf("needs adb on this PC") > 0)
            // Enter in the search box is a tap on the first match.
            page.activate(page.shown[0])
            verify(!findChild(page, "appActions").opened)
            // A turned-off app still offers turning it on.
            page.activate(radio)
            verify(findChild(page, "appActions").opened)
            verify(shown("turnOnButton"))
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
    }
}
