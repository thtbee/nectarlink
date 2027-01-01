// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// A brief confirmation pill over the mirrored phone: screenshots,
// recordings, file drops.
Rectangle {
    id: noticePill
    required property Window win
    required property Item video
    required property MirrorHintBanner hintBanner
    required property DropArea mirrorDropArea

    objectName: "mirrorNoticePill"
    readonly property string pillText: mirrorDropArea.enabled && mirrorDropArea.containsDrag
        ? qsTranslate("MirrorWindow", "Release to send files to %1").arg(win.deviceName.length > 0 ? win.deviceName : qsTranslate("MirrorWindow", "phone"))
        : (win.localNotice || win.info.notice || "")
    readonly property real maxWidth: Math.max(48, win.picWidth - 24)
    TextMetrics {
        id: noticeMetrics
        font: noticeTxt.font
        text: noticePill.pillText
    }
    anchors.horizontalCenter: video.horizontalCenter
    anchors.bottom: hintBanner.wanted ? hintBanner.top : parent.bottom
    anchors.bottomMargin: hintBanner.wanted ? 8 : 16
    width: Math.min(maxWidth, Math.ceil(Math.max(noticeMetrics.width, noticeMetrics.advanceWidth)) + 28)
    height: noticeTxt.implicitHeight + 12
    radius: noticeTxt.lineCount > 1 ? Theme.radiusMd : height / 2
    color: Qt.rgba(0, 0, 0, 0.78)
    visible: opacity > 0
    opacity: pillText.length > 0 ? 1 : 0
    Accessible.role: Accessible.AlertMessage
    Accessible.name: pillText
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
    Txt {
        id: noticeTxt
        objectName: "mirrorNoticeText"
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        maximumLineCount: 3
        elide: Text.ElideRight
        role: "caption"
        color: "white"
        text: noticePill.pillText
    }
}
