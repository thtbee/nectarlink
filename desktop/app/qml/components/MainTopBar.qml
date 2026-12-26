// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The main window's title bar: back to Home, the page's title and the
// screen sharing pill. Its action buttons are placed with it in MainWindow.
Item {
    required property NativeWindow window
    required property Item topBarActions

    height: Theme.topBarHeight
    IconButton {
        id: backToHome
        anchors.left: parent.left
        anchors.leftMargin: Theme.contentPadding - 6
        anchors.verticalCenter: parent.verticalCenter
        visible: window.page === "timeline" || window.page === "chat"
        iconPath: Icons.back
        label: qsTranslate("MainWindow", "Back to Home")
        onClicked: window.page = "home"
        Component.onCompleted: window.addCaptionHole(backToHome)
    }
    Txt {
        id: pageTitle
        anchors.left: backToHome.visible ? backToHome.right : parent.left
        anchors.leftMargin: backToHome.visible ? 6 : Theme.contentPadding
        anchors.verticalCenter: parent.verticalCenter
        // A long name leaves room for the actions, and for the sharing pill while it shows.
        width: Math.min(implicitWidth, Math.max(60, (sharingPill.rtl ? parent.width - topBarActions.x - topBarActions.width : topBarActions.x)
            - (backToHome.visible ? backToHome.width + Theme.contentPadding : Theme.contentPadding) - 16
            - (sharingPill.shown ? sharingPill.leastWidth + 16 : 0)))
        elide: Text.ElideRight
        text: window.page === "home" ? qsTranslate("MainWindow", "Home")
            : window.page === "notifications" ? qsTranslate("MainWindow", "Notifications")
            : window.page === "timeline" ? qsTranslate("MainWindow", "Timeline")
            : window.page === "chat" ? qsTranslate("MainWindow", "Chat with %1").arg(window.currentDeviceName)
            : window.page === "messages" ? qsTranslate("MainWindow", "Messages")
            : window.page === "calls" ? qsTranslate("MainWindow", "Calls")
            : window.page === "photos"
                ? (window.currentPage && window.currentPage.showingFiles === true ? qsTranslate("MainWindow", "Files") : qsTranslate("MainWindow", "Photos"))
            : window.page === "apps" ? qsTranslate("MainWindow", "Apps")
            : window.page === "deck" ? qsTranslate("MainWindow", "Deck")
            : window.page === "adb" ? qsTranslate("MainWindow", "adb commands")
            : window.page === "guide" ? qsTranslate("MainWindow", "Features guide")
            : qsTranslate("MainWindow", "Settings")
        role: "headline"
        size: 20
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }
    // Screen sharing: a live pill in the title bar, so the page never shifts. It sits
    // centered, and slides aside rather than overlap the title or the actions.
    Rectangle {
        id: sharingPill
        readonly property bool shown: Prompts.pcMirrorActive
        readonly property bool rtl: LayoutMirroring.enabled
        readonly property real titleEnd: rtl ? parent.width - pageTitle.x : pageTitle.x + pageTitle.width
        readonly property real actionsStart: rtl ? parent.width - topBarActions.x - topBarActions.width : topBarActions.x
        readonly property real room: actionsStart - titleEnd - 32
        readonly property real offset: Math.max(titleEnd + 16,
            Math.min((parent.width - width) / 2, actionsStart - width - 16))
        // The light and Stop alone, for a title bar with no room for the text.
        readonly property real leastWidth: 14 + 10 + 8 + stopSharing.width + 4
        readonly property bool camera: Prompts.pcMirrorCamera
        readonly property string fullText: camera
            ? (Prompts.pcMirrorDeviceName.length > 0
                ? qsTranslate("MainWindow", "Sharing webcam with %1").arg(Prompts.pcMirrorDeviceName)
                : qsTranslate("MainWindow", "Sharing webcam"))
            : Prompts.pcMirrorDeviceName.length > 0
                ? qsTranslate("MainWindow", "Sharing screen with %1").arg(Prompts.pcMirrorDeviceName)
                : qsTranslate("MainWindow", "Sharing screen")

        height: 34
        width: Math.max(leastWidth, Math.min(14 + 10 + 8 + sharingLabel.implicitWidth + 12 + stopSharing.width + 4, room))
        radius: height / 2
        x: rtl ? parent.width - width - offset : offset
        anchors.verticalCenter: parent.verticalCenter
        visible: shown || opacity > 0
        opacity: shown ? 1 : 0
        scale: shown ? 1 : 0.94
        color: Theme.errorContainer
        border.width: 1
        border.color: Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, Theme.dark ? 0.45 : 0.30)
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 240; easing.type: Easing.OutBack } }

        Accessible.role: Accessible.StatusBar
        Accessible.name: fullText

        // Live dot with a slow halo, like a recording light. It steps
        // at 30 frames a second: a soft glow needs no more, and an
        // animation would redraw the whole window at the display's rate.
        Item {
            id: liveDot
            width: 10; height: 10
            anchors.left: parent.left
            anchors.leftMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            Rectangle {
                id: halo
                objectName: "sharingHalo"
                anchors.centerIn: parent
                width: 10; height: 10; radius: 5
                color: Theme.error
                // 0 to 1 over each 1.4 s pulse, eased out (cubic).
                property real phase: 0
                readonly property real eased: 1 - Math.pow(1 - phase, 3)
                opacity: haloClock.running ? 0.45 * (1 - eased) : 0
                scale: 1 + 1.4 * eased
                Timer {
                    id: haloClock
                    interval: 33
                    repeat: true
                    running: sharingPill.shown && sharingPill.visible
                        && window.visible
                        && window.visibility !== Window.Minimized
                        && window.visibility !== Window.Hidden
                        && !Theme.reduceMotion && Qt.application.state === Qt.ApplicationActive
                    onTriggered: halo.phase = (Date.now() % 1400) / 1400
                }
            }
            Rectangle {
                anchors.centerIn: parent
                width: 8; height: 8; radius: 4
                color: Theme.error
            }
        }
        Txt {
            id: sharingLabel
            anchors.left: liveDot.right
            anchors.leftMargin: 8
            anchors.right: stopSharing.left
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            visible: width > 24
            text: sharingPill.fullText
            role: "label"
            color: Theme.errorContainerContent
            elide: Text.ElideRight
        }
        Button {
            id: stopSharing
            anchors.right: parent.right
            anchors.rightMargin: 4
            anchors.verticalCenter: parent.verticalCenter
            size: "sm"
            variant: "tonal"
            text: qsTranslate("MainWindow", "Stop")
            Accessible.name: sharingPill.camera
                ? qsTranslate("MainWindow", "Stop sharing this PC's webcam")
                : qsTranslate("MainWindow", "Stop sharing this PC's screen")
            onClicked: Prompts.stopPcMirror()
            Component.onCompleted: window.addCaptionHole(stopSharing)
        }
    }
}
