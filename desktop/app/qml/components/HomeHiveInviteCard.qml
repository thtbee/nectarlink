// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The one-time invitation on Home to try the Hive theme, with a small window
// onto its comb.
Card {
    id: hiveInvite
    required property Item page

    color: Theme.homeCardColor

    property alias hiveSampleAwake: hiveSampleAwake
    visible: Preferences.walkthroughCompleted && Preferences.whatsNewDismissed
             && !Preferences.hiveInviteDismissed && !Theme.hive && !page.editing
    padding: 14
    // The sample comb plays for a while after the card shows, the
    // window comes to the front or the pointer moves over Home, then
    // holds its frame: an idle Home doesn't redraw 30 times a second.
    readonly property bool windowActive: page.Window.window !== null && page.Window.window.active
    onVisibleChanged: if (visible) hiveSampleAwake.restart()
    Component.onCompleted: if (visible) hiveSampleAwake.restart()
    onWindowActiveChanged: if (windowActive) hiveSampleAwake.restart()
    Timer {
        id: hiveSampleAwake
        objectName: "hiveSampleAwake"
        interval: 10000
    }
    Item {
        width: parent.width
        height: Math.max(hiveSample.height, hiveInviteText.implicitHeight, hiveInviteButtons.implicitHeight)

        // A small window onto the comb, in Hive's own colors.
        Rectangle {
            id: hiveSample
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            width: 56; height: 56
            radius: 14
            color: Theme.dark ? "#121214" : "#FFF8F3"
            border.width: 1
            border.color: Theme.dark ? Qt.rgba(1.0, 0.73, 0.37, 0.24) : Qt.rgba(0.54, 0.32, 0.0, 0.20)
            HiveBackdrop {
                objectName: "hiveSampleComb"
                anchors.fill: parent
                corner: parent.radius
                growIn: false
                animate: !Theme.reduceMotion && !Appearance.powerSaver
                paused: !hiveSampleAwake.running || !hiveInvite.windowActive || Theme.softwareRendering
                cell: 9
                lineColor: Theme.dark ? Qt.rgba(1.0, 0.73, 0.37, 0.28) : Qt.rgba(0.54, 0.32, 0.0, 0.16)
                glowColor: Theme.dark ? Qt.rgba(1.0, 0.62, 0.18, 0.70) : Qt.rgba(1.0, 0.72, 0.37, 0.75)
                origin: Qt.point(width / 2, height / 2)
            }
            PathIcon {
                anchors.centerIn: parent
                size: 22
                path: Icons.mark
                largePath: Icons.markLarge
                color: Theme.brandMark
            }
        }
        Column {
            id: hiveInviteText
            anchors.left: hiveSample.right
            anchors.leftMargin: 14
            anchors.right: hiveInviteButtons.left
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            Txt {
                width: parent.width
                role: "title"
                text: qsTranslate("HomePage", "Try Hive, the new theme")
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                text: qsTranslate("HomePage", "Honey on charcoal or warm wax, with a living honeycomb behind the app. Change it any time in Settings › Appearance.")
                wrapMode: Text.WordWrap
            }
        }
        Row {
            id: hiveInviteButtons
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Button {
                variant: "text"
                size: "sm"
                text: qsTranslate("HomePage", "Not now")
                onClicked: Preferences.hiveInviteDismissed = true
            }
            Button {
                variant: "tonal"
                size: "sm"
                iconPath: Icons.sparkle
                text: qsTranslate("HomePage", "Try Hive")
                onClicked: {
                    Preferences.hiveInviteDismissed = true
                    Preferences.theme = "hive"
                }
            }
        }
    }
}
