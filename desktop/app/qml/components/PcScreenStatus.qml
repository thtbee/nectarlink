// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Another PC's window without its picture: waiting for its user's answer, or
// why there's nothing to see, with what to do about it.
Rectangle {
    id: status
    // The window (PcScreenWindow).
    required property var win
    readonly property string why: win.pc.why || ""
    readonly property bool ended: win.phase === "ended"
    readonly property string pcName: win.deviceName
    // Allowed already, but its desktop is out of sight: nothing is asked there.
    readonly property string away: win.phase === "asking" ? (win.pc.away || "") : ""
    // A monitor that lost its connection: it comes back by itself.
    readonly property bool returning: win.phase === "asking" && win.pc.returning === true

    // That can take hours, and nobody may be there: nothing moves on the screen then.
    readonly property bool resting: returning || away.length > 0

    // The monitor that was chosen isn't among that PC's screens now. No other is shown
    // for it by itself.
    readonly property bool missing: !ended && win.pc.missing === true && away.length === 0

    color: Theme.surface

    Column {
        anchors.centerIn: parent
        width: Math.min(parent.width - 48, 340)
        spacing: 14
        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            objectName: "pcScreenStatusSpinner"
            visible: !status.ended && !status.resting
            width: 28; height: 28
        }
        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: status.ended || status.resting
            size: Theme.icon2xl
            name: Icons.desktop
            color: Theme.surfaceContentVariant
        }
        Txt {
            objectName: "pcScreenStatusTitle"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "title"
            text: status.away.length > 0 ? qsTranslate("MirrorWindow", "Starting…")
                : status.missing ? qsTranslate("PcScreenWindow", "The monitor isn't there")
                : status.returning ? qsTranslate("PcScreenWindow", "Waiting for %1").arg(status.pcName)
                : status.win.phase === "asking" ? qsTranslate("PcScreenWindow", "Allow it on %1").arg(status.pcName)
                : !status.ended ? qsTranslate("MirrorWindow", "Starting…")
                : status.why === "refused" ? qsTranslate("PcScreenWindow", "Not allowed on %1").arg(status.pcName)
                : status.why === "views_this_pc" ? qsTranslate("PcScreenWindow", "%1 is looking at this PC").arg(status.pcName)
                : qsTranslate("PcScreenWindow", "%1's screen has stopped").arg(status.pcName)
        }
        Txt {
            objectName: "pcScreenStatusText"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            visible: text.length > 0
            role: "body"
            muted: true
            text: status.away === "locked" ? qsTranslate("PcScreenWindow", "%1 is locked. Unlock it there to go on.").arg(status.pcName)
                : status.away === "secure" ? qsTranslate("PcScreenWindow", "Windows is asking for permission on %1. Answer it there to go on.").arg(status.pcName)
                : status.missing ? qsTranslate("PcScreenWindow", "It shows here once it's back. You can also pick another one.")
                : status.returning && status.win.pc.inUse === true
                    ? qsTranslate("PcScreenWindow", "Another device is looking at it now. The monitor comes back by itself.")
                : status.returning ? qsTranslate("PcScreenWindow", "The connection was lost. The monitor comes back by itself.")
                : status.win.phase === "asking" ? qsTranslate("PcScreenWindow", "%1 asks whether this PC may see its screen.").arg(status.pcName)
                : !status.ended ? ""
                : status.why === "refused" ? qsTranslate("PcScreenWindow", "You can ask again in a minute.")
                : status.why === "ask_again" ? qsTranslate("PcScreenWindow", "Try again asks on %1. Choose Allow for this device there, and it comes back by itself next time.").arg(status.pcName)
                : status.why === "views_this_pc" ? qsTranslate("PcScreenWindow", "Stop that first, then you can see its screen.")
                : (status.win.info.reason || "")
        }
        Repeater {
            model: status.missing ? status.win.screens : []
            delegate: Button {
                required property var modelData
                objectName: "pcScreenInstead" + modelData.number
                anchors.horizontalCenter: parent?.horizontalCenter
                variant: "tonal"
                text: [qsTranslate("PcScreenWindow", "Screen %1").arg(Format.digits(modelData.number)),
                       modelData.name].filter(t => t.length > 0).join(" · ")
                onClicked: Mirror.pickScreen(status.win.mirrorKey, modelData.id)
            }
        }
        Button {
            objectName: "pcScreenCancel"
            anchors.horizontalCenter: parent.horizontalCenter
            visible: !status.ended
            variant: "text"
            text: qsTranslate("HomePage", "Cancel")
            onClicked: status.win.close()
        }
        Button {
            objectName: "pcScreenStopSharing"
            anchors.horizontalCenter: parent.horizontalCenter
            // Once it's stopped, Try again takes its place.
            visible: status.ended && status.why === "views_this_pc" && Prompts.pcMirrorActive
            variant: "tonal"
            text: qsTranslate("App", "Stop sharing")
            onClicked: Prompts.stopPcMirror()
        }
        Button {
            objectName: "pcScreenAgain"
            anchors.horizontalCenter: parent.horizontalCenter
            visible: status.ended && !(status.why === "views_this_pc" && Prompts.pcMirrorActive)
            variant: "tonal"
            text: qsTranslate("MirrorWindow", "Try again")
            onClicked: Mirror.reopen(status.win.mirrorKey)
        }
    }
}
