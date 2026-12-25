// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Calls: what media playing on this PC does while a phone call
// rings or goes on (#1090), on Preferences.callMedia ("pause", "lower" or
// "nothing", CallMedia in settings/types.rs), and whether a call the phone keeps
// quiet leaves it alone until it's answered, on
// Preferences.callMediaSkipQuiet.
Column {
    id: callMediaRows
    spacing: 0
    // The rows, for tests.
    readonly property Item mediaRow: callMediaRow
    readonly property Item quietRow: callQuietRow

    property bool canPause: Qt.platform.os !== "osx"
    readonly property string effectiveMedia: !canPause && Preferences.callMedia === "pause" ? "nothing" : Preferences.callMedia
    readonly property var options: [
        { value: "pause", label: qsTr("Pause") },
        { value: "lower", label: qsTr("Lower the volume") },
        { value: "nothing", label: qsTr("Nothing") }
    ].filter(option => canPause || option.value !== "pause")

    ListRow {
        id: callMediaRow
        // settings:calls:call-media
        objectName: "call-media"
        width: parent.width
        iconPath: StrokeIcons.pause
        newKey: "call-media"
        title: qsTr("Media during calls")
        description: callMediaRows.canPause
            ? qsTr("While your phone rings or is in a call. Paused media plays again and the volume goes back when it ends.")
            : qsTr("On a Mac, NectarLink can lower the volume but can't pause playback.")
        property string searchKeywords: qsTr("Pause media during calls")
        Segmented {
            maxWidth: Math.max(180, callMediaRow.width - 32)
            options: callMediaRows.options
            value: callMediaRows.effectiveMedia
            onPicked: (val) => Preferences.callMedia = val
        }
    }

    Divider { width: parent.width; visible: callQuietRow.visible }

    ListRow {
        id: callQuietRow
        visible: callMediaRows.effectiveMedia !== "nothing"
        width: parent.width
        subRow: true
        title: qsTr("Not for calls my phone keeps quiet")
        description: qsTr("When Do Not Disturb, vibrate or silent keeps a call from ringing on your phone, media here keeps playing until you answer.")
        Toggle {
            label: callQuietRow.title
            checked: Preferences.callMediaSkipQuiet
            onToggled: (on) => Preferences.callMediaSkipQuiet = on
        }
    }
}
