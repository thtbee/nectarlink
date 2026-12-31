// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.components as PlasmaComponents
import org.kde.kirigami as Kirigami
import "../code/widget.js" as Widget

// One of a phone's notifications. All its words are other people's: plain, always.
RowLayout {
    id: item

    required property var widget
    required property var entry

    readonly property string app: Widget.oneLine(entry.appName || entry.app)
    readonly property string title: Widget.oneLine(entry.title || "")
    readonly property bool reached: answer.visualFocus || dismiss.visualFocus

    spacing: Kirigami.Units.largeSpacing

    Accessible.role: Accessible.Grouping
    Accessible.name: [app, title].filter(words => words !== "").join(", ")
    Accessible.description: entry.text || ""

    Kirigami.Icon {
        Layout.alignment: Qt.AlignTop
        Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
        Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
        source: item.entry.iconPath || "notifications-symbolic"
        fallback: "notifications-symbolic"
    }

    ColumnLayout {
        spacing: 0

        RowLayout {
            spacing: Kirigami.Units.smallSpacing

            PlasmaComponents.Label {
                Layout.fillWidth: true
                text: item.app
                textFormat: Text.PlainText
                font: Kirigami.Theme.smallFont
                opacity: 0.75
                elide: Text.ElideRight
                maximumLineCount: 1
            }
            PlasmaComponents.Label {
                readonly property date at: new Date(item.entry.timestampMs)
                text: Widget.sameDay(at, new Date()) ? at.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
                    : at.toLocaleDateString(Qt.locale(), Locale.ShortFormat)
                textFormat: Text.PlainText
                font: Kirigami.Theme.smallFont
                opacity: 0.75
            }
        }

        PlasmaComponents.Label {
            Layout.fillWidth: true
            visible: text !== ""
            text: item.entry.contentHidden ? i18nc("@info in place of a notification's words", "Hidden, as on the phone's lock screen")
                : item.title
            textFormat: Text.PlainText
            font.bold: !item.entry.contentHidden
            elide: Text.ElideRight
            maximumLineCount: 1
        }
        PlasmaComponents.Label {
            Layout.fillWidth: true
            visible: text !== ""
            text: item.entry.text || ""
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            elide: Text.ElideRight
            maximumLineCount: 3
        }
    }

    PlasmaComponents.ToolButton {
        id: answer
        Layout.alignment: Qt.AlignTop
        visible: item.entry.replies === true
        display: PlasmaComponents.AbstractButton.IconOnly
        icon.name: "mail-reply-sender-symbolic"
        text: i18nc("@action:button opens the notification in NectarLink, to answer it there", "Reply…")
        Accessible.description: item.Accessible.name
        onClicked: item.widget.reply(item.entry)
        PlasmaComponents.ToolTip.text: text
        PlasmaComponents.ToolTip.visible: hovered
        PlasmaComponents.ToolTip.delay: Kirigami.Units.toolTipDelay
    }
    PlasmaComponents.ToolButton {
        id: dismiss
        Layout.alignment: Qt.AlignTop
        visible: item.entry.dismissible === true
        display: PlasmaComponents.AbstractButton.IconOnly
        icon.name: "window-close-symbolic"
        text: i18nc("@action:button takes a notification away, on the phone too", "Dismiss")
        Accessible.description: item.Accessible.name
        onClicked: item.widget.dismiss(item.entry)
        PlasmaComponents.ToolTip.text: text
        PlasmaComponents.ToolTip.visible: hovered
        PlasmaComponents.ToolTip.delay: Kirigami.Units.toolTipDelay
    }
}
