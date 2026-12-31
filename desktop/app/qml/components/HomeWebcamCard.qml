// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Home's webcam card: the phone as this PC's webcam, its picture, source and
// resolution, while it streams.
HomeCardFrame {
    id: webcamFrame
    required property Item home
    required property Item page
    required property Item column
    required property HomeGrid grid
    required property Flickable homeFlick

    ownHeader: true
    video: available
    readonly property bool isThisPhone: home.webcamOn
    available: isThisPhone
    restingNote: qsTranslate("HomePage", "Shows while the phone is this PC's webcam")
    // Scrolled out of sight, or Small, it asks for no pictures.
    readonly property bool inView: {
        const top = column.y + home.y + grid.y + webcamFrame.y - homeFlick.contentY
        return top + webcamFrame.height > 0 && top < homeFlick.height
    }
    readonly property bool previewWanted: isThisPhone && size !== "s" && visible && home.visible && inView
        && webcamFrame.Window.window !== null && webcamFrame.Window.window.visible
        && webcamFrame.Window.window.visibility !== Window.Minimized
    property bool asked: false
    // A window or a video file shows on every phone's Home, and going from one to
    // another the new card can ask before the old one lets go: only the last to ask
    // turns the picture off.
    function requestPreview(wanted) {
        if (asked === wanted) return
        asked = wanted
        if (wanted)
            page.previewCard = webcamFrame
        else if (page && page.previewCard && page.previewCard !== webcamFrame)
            return
        else if (page)
            page.previewCard = null
        Webcam.setPreviewVisible("home", wanted)
    }
    onPreviewWantedChanged: requestPreview(previewWanted)
    Component.onCompleted: requestPreview(previewWanted)
    Component.onDestruction: requestPreview(false)
    Column {
        width: parent.width
        height: visible ? implicitHeight : 0
        visible: webcamFrame.available
        spacing: 10
        Item {
            width: parent.width
            height: Math.max(webcamHeaderLeft.height, webcamStopBtn.height)
            Row {
                id: webcamHeaderLeft
                anchors.left: parent.left
                anchors.right: webcamWindowBtn.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: Theme.iconLg
                    name: Icons.video
                    color: Theme.primary
                }
                Column {
                    width: parent.width - 32
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1
                    Txt {
                        width: parent.width
                        text: qsTranslate("HomePage", "Webcam")
                        role: "label"
                        elide: Text.ElideRight
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        muted: true
                        elide: Text.ElideRight
                        text: Webcam.statusText.length > 0
                              ? Webcam.statusText
                              : qsTranslate("HomePage", "Streaming from %1").arg(home.name)
                    }
                }
            }
            // The same picture in a window of its own (Discussion 941):
            // the window is a phone's, so not for a window or video file.
            IconButton {
                id: webcamWindowBtn
                anchors.right: webcamStopBtn.left
                anchors.rightMargin: 4
                anchors.verticalCenter: parent.verticalCenter
                visible: home.webcamUsesPhone(Webcam.activeSource)
                width: visible ? implicitWidth : 0
                iconPath: Icons.popOut
                label: qsTranslate("HomePage", "Open in a window")
                onClicked: Webcam.openWindow(home.deviceId)
            }
            Button {
                id: webcamStopBtn
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                iconPath: Icons.close
                text: qsTranslate("HomePage", "Stop")
                onClicked: Webcam.stop()
            }
        }
        Rectangle {
            visible: webcamFrame.size !== "s"
            width: parent.width
            height: Math.round(width * 9 / 16)
            radius: Theme.radiusMd
            color: "#121318"
            border.width: 1
            border.color: Theme.outlineVariant
            clip: true
            VideoView {
                anchors.fill: parent
                stream: "webcam"
            }
        }
        Flow {
            width: parent.width
            spacing: 6
            // What streams: switched here without going to Settings (#1351).
            Button {
                id: webcamSourceBtn
                objectName: "webcamSourceButton"
                variant: "outline"
                size: "sm"
                iconPath: Icons.switchCamera
                text: home.webcamSourceLabel(Webcam.activeSource)
                Accessible.description: qsTranslate("HomePage", "Webcam source")
                onClicked: home.openWebcamMenu(webcamSourceBtn, 0, webcamSourceBtn.height + 4, false,
                                               Theme.focusVisible(webcamSourceBtn))
            }
            Segmented {
                visible: Webcam.activeSource === "camera"
                options: [
                    { value: "back", label: qsTranslate("HomePage", "Back") },
                    { value: "front", label: qsTranslate("HomePage", "Front") }
                ]
                value: Webcam.camera
                onPicked: (v) => Webcam.setCamera(v)
            }
            Segmented {
                // 4K only when the phone's camera in use can stream it, or for non-camera sources.
                options: [
                    { value: "720", label: "720p" },
                    { value: "1080", label: "1080p" }
                ].concat(Webcam.uhd || Webcam.activeSource !== "camera" ? [{ value: "2160", label: "4K" }] : [])
                value: String(Webcam.height)
                onPicked: (v) => Webcam.setResolution(Number(v))
            }
            Button {
                variant: Webcam.mirror ? "tonal" : "outline"
                size: "sm"
                iconPath: Icons.mirror
                text: qsTranslate("HomePage", "Mirror")
                onClicked: Webcam.setMirrorImage(!Webcam.mirror)
            }
        }
    }
}
