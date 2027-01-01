// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kcmutils as KCM
import org.kde.kirigami as Kirigami
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import "../code/widget.js" as Widget

KCM.SimpleKCM {
    id: page

    property string cfg_panelShows
    property string cfg_device
    property string cfg_deviceName
    property alias cfg_showConnection: connection.checked
    property alias cfg_showRing: ring.checked
    property alias cfg_showClipboard: clipboard.checked
    property alias cfg_showFiles: files.checked
    property alias cfg_showClear: clear.checked
    property alias cfg_showNotifications: notifications.checked
    property alias cfg_showMedia: media.checked

    // Plasma sets these too.
    property string cfg_panelShowsDefault
    property string cfg_deviceDefault
    property string cfg_deviceNameDefault
    property bool cfg_showConnectionDefault
    property bool cfg_showRingDefault
    property bool cfg_showClipboardDefault
    property bool cfg_showFilesDefault
    property bool cfg_showClearDefault
    property bool cfg_showNotificationsDefault
    property bool cfg_showMediaDefault

    // The paired devices, and the chosen one even while NectarLink is closed.
    readonly property var choices: {
        const found = (agent.status ? agent.status.devices : []).map(d => ({ id: d.id, name: Widget.oneLine(d.name) }))
        if (cfg_device !== "" && !found.some(d => d.id === cfg_device))
            found.push({ id: cfg_device, name: cfg_deviceName || cfg_device.slice(0, 8) })
        return [{ id: "", name: i18nc("@item:inlistbox", "Whichever is connected") }].concat(found)
    }

    // On the desktop it's always open, until it's made as small as an icon.
    readonly property bool onDesktop: Plasmoid.formFactor === PlasmaCore.Types.Planar

    Agent { id: agent }

    Kirigami.FormLayout {
        QQC2.ComboBox {
            Kirigami.FormData.label: page.onDesktop ? i18nc("@label:listbox what the widget shows", "When small:")
                : i18nc("@label:listbox", "In the panel:")
            textRole: "name"
            valueRole: "value"
            model: [
                { value: "both", name: i18nc("@item:inlistbox", "Icon and percentage") },
                { value: "icon", name: i18nc("@item:inlistbox", "Icon") },
                { value: "percentage", name: i18nc("@item:inlistbox", "Percentage") },
            ]
            currentIndex: model.findIndex(entry => entry.value === page.cfg_panelShows)
            onActivated: page.cfg_panelShows = currentValue
        }

        QQC2.ComboBox {
            id: device
            Kirigami.FormData.label: page.onDesktop ? i18nc("@label:listbox", "Device when small:")
                : i18nc("@label:listbox", "Device in the panel:")
            // A long name doesn't widen the page.
            Layout.maximumWidth: Kirigami.Units.gridUnit * 18
            textRole: "name"
            valueRole: "id"
            model: page.choices
            currentIndex: page.choices.findIndex(entry => entry.id === page.cfg_device)
            // The list's own rows would read a name as rich text.
            delegate: QQC2.ItemDelegate {
                id: choice
                required property int index
                required property var modelData
                width: ListView.view ? ListView.view.width : implicitWidth
                highlighted: device.highlightedIndex === index
                text: modelData.name
                contentItem: QQC2.Label {
                    text: choice.text
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    color: choice.highlighted ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                }
            }
            onActivated: index => {
                const chosen = page.choices[index]
                page.cfg_deviceName = chosen.id === "" ? "" : chosen.name
                page.cfg_device = chosen.id
            }
        }

        Item { Kirigami.FormData.isSection: true }

        QQC2.CheckBox {
            id: connection
            Kirigami.FormData.label: i18nc("@title:group", "When opened, show:")
            text: i18nc("@option:check whether it's over Wi-Fi, USB and so on", "Connection type")
        }
        QQC2.CheckBox {
            id: ring
            text: i18nc("@option:check", "Ring")
        }
        QQC2.CheckBox {
            id: clipboard
            text: i18nc("@option:check", "Send clipboard")
        }
        QQC2.CheckBox {
            id: files
            text: i18nc("@option:check", "Send files")
        }
        QQC2.CheckBox {
            id: clear
            text: i18nc("@option:check", "Clear notifications")
        }
        QQC2.CheckBox {
            id: notifications
            text: i18nc("@option:check", "Notifications")
        }
        QQC2.CheckBox {
            id: media
            text: i18nc("@option:check", "What's playing")
        }
    }
}
