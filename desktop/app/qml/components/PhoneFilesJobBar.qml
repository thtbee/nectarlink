// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The Files job running, with its progress and Stop.
Rectangle {
    id: jobBar
    required property Item pane

    objectName: "filesJob"
    anchors.bottom: parent.bottom
    width: parent.width
    height: pane.busy ? 52 : 0
    clip: true
    color: Theme.surfaceContainer
    // Its room is there at once; it slides up into it.
    Glide {}
    readonly property real progress: PhoneFiles.jobBytes > 0 ? Math.min(1, PhoneFiles.jobBytesDone / PhoneFiles.jobBytes)
        : PhoneFiles.jobFiles > 0 ? Math.min(1, PhoneFiles.jobFilesDone / PhoneFiles.jobFiles) : -1
    readonly property bool stoppable: ["open", "save", "upload", "delete", "move", "drag"].indexOf(PhoneFiles.job) >= 0
    readonly property string text: {
        const name = PhoneFiles.jobName
        const many = PhoneFiles.jobFiles > 0
        if (PhoneFiles.jobWaiting)
            return qsTranslate("SettingsPage", "Waiting for the phone")
        switch (PhoneFiles.job) {
        case "open": return qsTranslate("PhoneFilesPane", "Opening %1…").arg(name)
        case "save": return name.length > 0 ? qsTranslate("PhoneFilesPane", "Saving %1…").arg(name)
            : many ? qsTranslate("PhoneFilesPane", "Saving %1 of %n files…", "", PhoneFiles.jobFiles).arg(PhoneFiles.jobFilesDone)
            : qsTranslate("PhoneFilesPane", "Getting ready to save…")
        case "upload": return name.length > 0 ? qsTranslate("PhoneFilesPane", "Sending %1 to the phone…").arg(name)
            : many ? qsTranslate("PhoneFilesPane", "Sending %1 of %n files…", "", PhoneFiles.jobFiles).arg(PhoneFiles.jobFilesDone)
            : qsTranslate("PhoneFilesPane", "Getting ready to send…")
        case "delete": return qsTranslate("PhoneFilesPane", "Deleting…")
        case "move": return name.length > 0 ? qsTranslate("PhoneFilesPane", "Moving %1…").arg(name)
            : qsTranslate("PhoneFilesPane", "Moving %1 of %n items…", "", PhoneFiles.jobFiles).arg(PhoneFiles.jobFilesDone)
        case "rename": return qsTranslate("PhoneFilesPane", "Renaming…")
        case "newFolder": return qsTranslate("PhoneFilesPane", "Making the folder…")
        case "drag": return name.length > 0 ? qsTranslate("PhoneFilesPane", "Getting %1 ready to drag…").arg(name)
            : many ? qsTranslate("PhoneFilesPane", "Getting %1 of %n files ready to drag…", "", PhoneFiles.jobFiles).arg(PhoneFiles.jobFilesDone)
            : qsTranslate("PhoneFilesPane", "Getting ready to drag…")
        default: return ""
        }
    }
    Divider { anchors.top: parent.top; width: parent.width }
    Txt {
        id: jobText
        objectName: "filesJobText"
        anchors.left: parent.left
        anchors.leftMargin: 20
        anchors.right: jobBytesText.visible ? jobBytesText.left : (stopButton.visible ? stopButton.left : parent.right)
        anchors.rightMargin: 12
        y: 9
        elide: Text.ElideMiddle
        role: "bodySmall"
        text: jobBar.text
        Accessible.role: Accessible.StaticText
        Accessible.name: text
    }
    Txt {
        id: jobBytesText
        objectName: "filesJobBytes"
        anchors.right: stopButton.visible ? stopButton.left : parent.right
        anchors.rightMargin: 12
        y: 9
        visible: PhoneFiles.jobBytes > 0
        role: "caption"
        muted: true
        text: qsTranslate("PhoneFilesPane", "%1 of %2").arg(pane.bytesText(PhoneFiles.jobBytesDone)).arg(pane.bytesText(PhoneFiles.jobBytes))
    }
    Rectangle {
        id: track
        objectName: "filesJobTrack"
        anchors.left: jobText.left
        anchors.right: stopButton.visible ? stopButton.left : parent.right
        anchors.rightMargin: 12
        y: 34
        height: 4
        radius: 2
        color: Theme.surfaceContainerHighest
        Accessible.role: Accessible.ProgressBar
        Accessible.name: jobBar.text
        Rectangle {
            height: parent.height
            radius: 2
            color: Theme.primary
            // Without a size to go by, a short piece sweeps across.
            width: jobBar.progress >= 0 ? parent.width * jobBar.progress : parent.width * 0.25
            readonly property real start: jobBar.progress >= 0 ? 0 : sweep.x
            x: LayoutMirroring.enabled ? parent.width - width - start : start
            Behavior on width { enabled: jobBar.progress >= 0 && !Theme.reduceMotion; NumberAnimation { duration: 160 } }
        }
        Item {
            id: sweep
            objectName: "filesJobSweep"
            // Not while the pane, or its window (hidden to the tray), is out of sight.
            readonly property bool windowShown: Window.window !== null
                && Window.window.visible
                && Window.window.visibility !== Window.Hidden
                && Window.window.visibility !== Window.Minimized
            readonly property bool moving: pane.busy && jobBar.progress < 0 && !Theme.reduceMotion
                && track.visible && windowShown
            LoopClock { id: sweepClock; running: sweep.moving; period: 1100; frameMs: 16 }
            x: track.width * 0.75 * sweepClock.swing
        }
    }
    Button {
        id: stopButton
        anchors.right: parent.right
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        visible: jobBar.stoppable
        variant: "text"
        size: "sm"
        text: qsTranslate("PhoneFilesPane", "Stop")
        onClicked: PhoneFiles.stop()
    }
}
