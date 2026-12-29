// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The title bar's action buttons, Update first while there is one. Commands and Clear chat say what they are;
// the others are icons with their names in a tip. MainTopBar says when there's
// no room for Commands' text (`tight`), or for any (`iconsOnly`).
Row {
    id: actions
    required property NativeWindow window
    property bool tight: false
    property bool iconsOnly: false
    // The panels under Refresh and What's new are open.
    property bool pendingOpen: false
    property bool whatsNewOpen: false
    property alias refreshButton: refresh
    property alias whatsNewButton: whatsNewBtn
    signal pendingToggled()
    signal whatsNewToggled()

    // How wide it all is with every text, without Commands' and with icons only, whichever shows.
    readonly property real wideWidth: {
        let sum = 0
        let count = 0
        for (const button of [updateTopBtn, paletteTopBtn, timelineTopBtn, clearChatTopBtn, customizeTopBtn, refresh, whatsNewBtn]) {
            if (!button.visible)
                continue
            sum += button.text.length > 0 ? button.fullWidth : button.implicitWidth
            count++
        }
        return Math.ceil(sum + spacing * Math.max(0, count - 1))
    }
    readonly property real tightWidth: wideWidth - (paletteTopBtn.visible ? paletteTopBtn.fullWidth - 32 : 0)
    readonly property real leastWidth: tightWidth - (clearChatTopBtn.visible ? clearChatTopBtn.fullWidth - 32 : 0)

    function spinRefresh() {
        if (!Theme.reduceMotion)
            spin.restart()
    }

    spacing: 2

    UpdateButton {
        id: updateTopBtn
        Component.onCompleted: window.addCaptionHole(updateTopBtn)
    }
    IconButton {
        id: paletteTopBtn
        objectName: "commandsButton"
        compact: true
        iconPath: Icons.search
        text: qsTranslate("MainWindow", "Commands")
        showText: !actions.tight
        label: Qt.platform.os !== "osx" && Preferences.commandPaletteHotkey.length > 0
            ? qsTranslate("MainWindow", "Command palette (%1)").arg(Preferences.commandPaletteHotkey)
            : Format.withKeys(qsTranslate("MainWindow", "Command palette (Ctrl+K)"))
        onClicked: AppController.openCommandPalette()
        Component.onCompleted: window.addCaptionHole(paletteTopBtn)
    }
    IconButton {
        id: timelineTopBtn
        objectName: "timelineButton"
        compact: true
        visible: (window.page === "home" || window.page === "timeline") && AppController.hasDevices
        iconPath: Icons.history
        tonal: window.page === "timeline"
        label: qsTranslate("MainWindow", "Timeline")
        onClicked: window.page = window.page === "timeline" ? "home" : "timeline"
        Component.onCompleted: window.addCaptionHole(timelineTopBtn)
    }
    // Clears the chat's notes on this PC (#1195); the page asks first.
    IconButton {
        id: clearChatTopBtn
        objectName: "clearChat"
        compact: true
        visible: window.page === "chat" && window.currentPage !== null
                 && window.currentPage.canClearChat === true
        iconPath: Icons.trash
        text: qsTranslate("MainWindow", "Clear chat")
        showText: !actions.iconsOnly
        onClicked: window.currentPage.askClearChat()
        Component.onCompleted: window.addCaptionHole(clearChatTopBtn)
    }
    // Arrange the cards on Home (#476); Ctrl+E too. While Home is
    // arranged, its own bar has Done.
    IconButton {
        id: customizeTopBtn
        objectName: "customizeHome"
        compact: true
        visible: window.page === "home" && AppController.hasDevices && window.currentPage !== null
                 && window.currentPage.canCustomize === true && window.currentPage.editing !== true
        iconPath: Icons.edit
        label: Format.withKeys(qsTranslate("MainWindow", "Customize Home (Ctrl+E)"))
        onClicked: window.currentPage.startCustomize()
        Component.onCompleted: window.addCaptionHole(customizeTopBtn)
    }
    // Reconnects and syncs with the phones (the title bar lets
    // clicks through here). Shows a count badge when items wait for
    // offline devices; clicking opens the pending sends panel (#1300).
    IconButton {
        id: refresh
        objectName: "syncButton"
        compact: true
        visible: AppController.hasDevices
            && (window.page === "home" || TransferList.waitingCount > 0 || TransferList.hasFailedOrExpiredQueue)
        iconPath: Icons.refresh
        spins: true
        badgeCount: TransferList.waitingCount
        dot: TransferList.waitingCount === 0 && TransferList.hasFailedOrExpiredQueue
        tonal: actions.pendingOpen
        label: TransferList.waitingCount > 0
            ? qsTranslate("MainWindow", "Waiting to send (%1)").arg(TransferList.waitingCount)
            : qsTranslate("MainWindow", "Refresh")
        onClicked: {
            if (TransferList.waitingCount > 0 || TransferList.hasFailedOrExpiredQueue || actions.pendingOpen) {
                actions.pendingToggled()
            } else {
                AppController.syncNow()
                actions.spinRefresh()
            }
        }
        NumberAnimation {
            id: spin
            target: refresh
            property: "iconRotation"
            from: 0; to: 360
            duration: 700
            easing.type: Easing.OutCubic
        }
        Component.onCompleted: window.addCaptionHole(refresh)
    }
    // What's new (#461), last on the right; its dot shows after an
    // update that brought something not seen yet.
    IconButton {
        id: whatsNewBtn
        objectName: "whatsNewButton"
        compact: true
        iconPath: Icons.whatsNew
        label: qsTranslate("MainWindow", "What's new")
        dot: Updater.whatsNewPending
        tonal: actions.whatsNewOpen
        onClicked: actions.whatsNewToggled()
        Component.onCompleted: window.addCaptionHole(whatsNewBtn)
    }
}
