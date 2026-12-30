// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.extras as PlasmaExtras
import org.kde.kirigami as Kirigami

// Clicked open, or large on the desktop: every paired device, or what's in the way.
PlasmaExtras.Representation {
    id: view

    required property var widget

    readonly property var devices: widget.devices
    readonly property bool media: Plasmoid.configuration.showMedia && !!widget.media && devices.length > 0

    // Plasma keeps a popup's last size, too large or too small for the next
    // thing it shows. On the desktop the size is the user's.
    readonly property bool popup: Plasmoid.formFactor !== PlasmaCore.Types.Planar
    readonly property int fitting: Math.min(Kirigami.Units.gridUnit * 28,
        devices.length > 0 ? implicitHeaderHeight + list.implicitHeight + (media ? player.implicitHeight : 0)
                           : popup ? implicitHeaderHeight + message.implicitHeight + Kirigami.Units.gridUnit * 3 : Kirigami.Units.gridUnit * 17)

    Layout.minimumWidth: Kirigami.Units.gridUnit * (popup ? 22 : 14)
    Layout.preferredWidth: Kirigami.Units.gridUnit * 22
    Layout.minimumHeight: popup ? fitting : Kirigami.Units.gridUnit * 10
    Layout.preferredHeight: fitting
    Layout.maximumHeight: popup ? fitting : -1
    collapseMarginsHint: true

    header: PlasmaExtras.PlasmoidHeading {
        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing

            Kirigami.Icon {
                Layout.leftMargin: Kirigami.Units.smallSpacing
                Layout.preferredWidth: Kirigami.Units.iconSizes.small
                Layout.preferredHeight: Kirigami.Units.iconSizes.small
                source: "nectarlink-symbolic"
                fallback: "smartphone-symbolic"
            }
            Kirigami.Heading {
                Layout.fillWidth: true
                level: 3
                text: Plasmoid.title
                textFormat: Text.PlainText
                elide: Text.ElideRight
            }
            PlasmaComponents.ToolButton {
                visible: view.devices.length > 0
                display: PlasmaComponents.AbstractButton.IconOnly
                icon.name: "window-symbolic"
                text: i18nc("@action:button", "Open NectarLink")
                onClicked: view.widget.openApp()
                PlasmaComponents.ToolTip.text: text
                PlasmaComponents.ToolTip.visible: hovered
                PlasmaComponents.ToolTip.delay: Kirigami.Units.toolTipDelay
            }
        }
    }

    contentItem: Item {
        PlasmaComponents.ScrollView {
            id: scroll
            anchors {
                fill: parent
                bottomMargin: view.media ? player.height : 0
            }
            visible: view.devices.length > 0
            contentWidth: availableWidth
            PlasmaComponents.ScrollBar.horizontal.policy: PlasmaComponents.ScrollBar.AlwaysOff

            ColumnLayout {
                id: list
                width: scroll.availableWidth
                spacing: 0

                Repeater {
                    // By number, so a change leaves the buttons and the focus where they are.
                    model: view.devices.length

                    ColumnLayout {
                        id: row
                        required property int index
                        spacing: 0

                        Line { visible: row.index > 0 }
                        DeviceItem {
                            Layout.fillWidth: true
                            widget: view.widget
                            // Gone for a moment while the list gets shorter.
                            device: view.devices[row.index] || ({ id: "", name: "", online: false })
                        }
                    }
                }
            }
        }

        ColumnLayout {
            id: player
            anchors {
                left: parent.left
                right: parent.right
                bottom: parent.bottom
            }
            visible: view.media
            spacing: 0

            Line {}
            Loader {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                active: view.media
                sourceComponent: MediaItem {
                    widget: view.widget
                    media: view.widget.media || ({ actions: [] })
                }
            }
        }

        PlasmaExtras.PlaceholderMessage {
            id: message
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 2
            visible: view.devices.length === 0 && text !== ""
            // Small on the desktop, the words and the button need the room.
            iconName: view.popup || view.height >= view.fitting ? view.widget.problem.icon : ""
            text: view.widget.problem.title
            explanation: view.widget.problem.text
            helpfulAction: view.widget.problem.action
        }
    }

    component Line: Kirigami.Separator {
        Layout.fillWidth: true
        opacity: 0.5
    }
}
