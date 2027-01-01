// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.components as PlasmaComponents
import org.kde.kirigami as Kirigami

// What plays, with its buttons. They name the player they were drawn for.
RowLayout {
    id: item

    required property var widget
    required property var media

    readonly property string title: media.title || media.app || ""

    spacing: 0

    ColumnLayout {
        Layout.leftMargin: Kirigami.Units.largeSpacing
        spacing: 0

        PlasmaComponents.Label {
            Layout.fillWidth: true
            text: item.title
            textFormat: Text.PlainText
            elide: Text.ElideRight
            maximumLineCount: 1
        }
        PlasmaComponents.Label {
            Layout.fillWidth: true
            visible: text !== ""
            text: item.media.artist || (item.media.title ? item.media.app : "") || ""
            textFormat: Text.PlainText
            font: Kirigami.Theme.smallFont
            opacity: 0.75
            elide: Text.ElideRight
            maximumLineCount: 1
        }
    }

    component PlayerButton: PlasmaComponents.ToolButton {
        required property string press
        display: PlasmaComponents.AbstractButton.IconOnly
        enabled: item.media.actions.indexOf(press) >= 0
        onClicked: item.widget.pressMedia(press, item.media)
        PlasmaComponents.ToolTip.text: text
        PlasmaComponents.ToolTip.visible: hovered
        PlasmaComponents.ToolTip.delay: Kirigami.Units.toolTipDelay
    }

    PlayerButton {
        press: "previous"
        icon.name: item.LayoutMirroring.enabled ? "media-skip-forward-symbolic" : "media-skip-backward-symbolic"
        text: i18nc("@action:button", "Previous track")
    }
    PlayerButton {
        press: item.media.playing ? "pause" : "play"
        icon.name: item.media.playing ? "media-playback-pause-symbolic" : "media-playback-start-symbolic"
        text: item.media.playing ? i18nc("@action:button", "Pause") : i18nc("@action:button", "Play")
    }
    PlayerButton {
        press: "next"
        icon.name: item.LayoutMirroring.enabled ? "media-skip-backward-symbolic" : "media-skip-forward-symbolic"
        text: i18nc("@action:button", "Next track")
    }
}
