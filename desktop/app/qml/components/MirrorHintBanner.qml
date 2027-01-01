// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// How to control the mirrored phone, until the phone allows it. It goes after
// eight seconds, so it doesn't stay over the picture, and comes back when
// someone clicks or scrolls the picture (MirrorWindow).
Rectangle {
    id: hintBanner
    required property Window win
    required property Item video

    property alias hintClose: hintClose
    property alias hintPulse: hintPulse
    LayoutMirroring.enabled: false
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.bottom: parent.bottom
    anchors.margins: 12
    anchors.leftMargin: 12 + (win.toolbarLeft ? win.sideStrip : 0)
    anchors.rightMargin: 12 + (win.toolbarLeft ? 0 : win.sideStrip)
    anchors.bottomMargin: 12 + (win.toolbarBottom ? win.strip : 0)
    height: Math.max(hint.implicitHeight + 20, 48)
    radius: Theme.radiusMd
    // It's there for as long as this says; it's seen until it has faded.
    readonly property bool wanted: win.phase === "showing" && video.frameSize.width > 0 && !win.canControl && !win.info.app && !hintClose.closed
    visible: wanted || opacity > 0
    enabled: wanted
    opacity: wanted ? 1 : 0
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    color: Qt.rgba(0, 0, 0, 0.72)

    // Not while the pointer or the keyboard is on it.
    Timer {
        objectName: "mirrorHintTimer"
        interval: 8000
        running: hintBanner.wanted && !hintHover.hovered && !notifyPhoneBtn.activeFocus && !hintClose.activeFocus
        onTriggered: hintClose.closed = true
    }
    HoverHandler { id: hintHover }

    SequentialAnimation {
        id: hintPulse
        NumberAnimation {
            target: hintBanner
            property: "scale"
            from: 1.0
            to: Theme.reduceMotion ? 1.0 : 1.03
            duration: 110
            easing.type: Easing.OutQuad
        }
        NumberAnimation {
            target: hintBanner
            property: "scale"
            from: Theme.reduceMotion ? 1.0 : 1.03
            to: 1.0
            duration: 140
            easing.type: Easing.InOutQuad
        }
    }

    Txt {
        id: hint
        objectName: "mirrorHintText"
        anchors.left: parent.left
        anchors.right: notifyPhoneBtn.visible ? notifyPhoneBtn.left : hintClose.left
        anchors.margins: 10
        anchors.verticalCenter: parent.verticalCenter
        wrapMode: Text.WordWrap
        role: "bodySmall"
        color: "white"
        text: win.inputBlocked && win.info.iphone === true
            ? qsTranslate("MirrorWindow", "You can watch an iPhone's screen here, but not control it.")
            : win.inputBlocked
            ? qsTranslate("MirrorWindow", "HarmonyOS only lets you view it here.")
              // Huawei's HDC tool can do it instead (#541).
              + " " + qsTranslate("MirrorWindow", "To control it, set up HDC in Settings › Control.")
            : qsTranslate("MirrorWindow", "To control the phone, turn on Assist in NectarLink's settings on the phone.")
    }
    Button {
        id: notifyPhoneBtn
        objectName: "mirrorNotifyPhone"
        anchors.right: hintClose.left
        anchors.rightMargin: 4
        anchors.verticalCenter: parent.verticalCenter
        // Nothing to ask a phone that can't turn control on (#541).
        visible: !win.inputBlocked
        variant: "tonal"
        size: "sm"
        text: qsTranslate("MirrorWindow", "Notify phone")
        onClicked: Mirror.requestControl(win.mirrorKey)
    }
    IconButton {
        id: hintClose
        property bool closed: false
        anchors.right: parent.right
        anchors.rightMargin: 4
        anchors.verticalCenter: parent.verticalCenter
        iconPath: Icons.close
        iconColor: "white"
        label: qsTranslate("MirrorWindow", "Hide")
        onClicked: closed = true
    }
}
