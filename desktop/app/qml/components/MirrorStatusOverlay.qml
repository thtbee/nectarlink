// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Before the mirrored picture: waiting for the phone, or why it ended.
Rectangle {
    id: overlay
    required property Window win
    required property Item video

    // With Elevated the phone shares its whole screen after a yes: Android doesn't ask what to share.
    readonly property bool elevated: {
        if (win.phase !== "asking" || AppController.capsRevision < 0)
            return false
        try { return JSON.parse(AppController.peerPermissions(win.info.device || "") || "{}").power === "elevated" } catch (e) { return false }
    }

    // The connection was lost, and the picture comes back by itself (#1877): there's nothing to tap.
    readonly property bool returning: win.phase === "asking" && win.info.returning === true

    anchors.fill: parent
    visible: win.phase !== "showing" || video.frameSize.width <= 0
    color: Theme.surface
    Column {
        anchors.centerIn: parent
        width: Math.min(parent.width - 48, 320)
        spacing: 14
        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: win.phase !== "ended"
            width: 28; height: 28
        }
        RoundedImage {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: win.phase === "ended" && win.info.app === true && (win.info.icon || "").length > 0
            width: 40; height: 40
            radius: 10
            source: win.phase === "ended" ? (win.info.icon || "") : ""
            sourceSize: Qt.size(80, 80)
        }
        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: win.phase === "ended" && !(win.info.app === true && (win.info.icon || "").length > 0)
            size: Theme.icon2xl
            name: Icons.mirror
            color: Theme.surfaceContentVariant
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "title"
            text: overlay.returning ? qsTranslate("PcScreenWindow", "Waiting for %1").arg(win.deviceName)
                : win.phase === "asking" ? (win.info.app ? qsTranslate("MirrorWindow", "Opening %1").arg(win.info.title) : qsTranslate("MirrorWindow", "Allow it on your phone"))
                : win.phase === "ended" ? (win.info.app ? qsTranslate("MirrorWindow", "%1 closed").arg(win.info.title) : qsTranslate("MirrorWindow", "Mirroring stopped"))
                : qsTranslate("MirrorWindow", "Starting…")
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: overlay.returning ? qsTranslate("Mirror", "The connection to %1 was lost.").arg(win.deviceName)
                  : win.phase === "asking" && win.info.iphone === true
                  ? qsTranslate("MirrorWindow", "In NectarLink on %1, choose to share the screen.").arg(win.deviceName)
                  : win.phase === "asking" && !win.info.app
                  ? (overlay.elevated ? qsTranslate("MediaHandoffToggles", "Tap the notification on %1")
                                      : qsTranslate("MirrorWindow", "Tap the notification on %1, then choose to share the entire screen.")).arg(win.deviceName)
                  : win.phase === "ended" ? ((win.info.reason || "").length > 0 ? win.info.reason
                                            : win.info.app ? qsTranslate("MirrorWindow", "The app closed on %1.").arg(win.deviceName)
                                            : qsTranslate("MirrorWindow", "The phone stopped sharing its screen."))
                  : ""
        }
        Button {
            objectName: "mirrorStatusCancel"
            anchors.horizontalCenter: parent.horizontalCenter
            visible: overlay.returning
            variant: "text"
            text: qsTranslate("HomePage", "Cancel")
            onClicked: win.close()
        }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: win.phase === "ended"
            variant: "tonal"
            text: win.info.app ? qsTranslate("MirrorWindow", "Open again") : qsTranslate("MirrorWindow", "Try again")
            onClicked: Mirror.reopen(win.mirrorKey)
        }
    }
}
