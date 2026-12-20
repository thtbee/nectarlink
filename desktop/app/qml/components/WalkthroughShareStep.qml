// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 5: choose what to share.
ColumnLayout {
    required property Item walkthrough

    Layout.fillWidth: true
    spacing: 14
    visible: walkthrough.step === 4

    // B.4: Read-only two-column summary when no phone is paired yet
    ColumnLayout {
        Layout.fillWidth: true
        spacing: 14
        visible: !walkthrough.hasPairedDevice

        GridLayout {
            Layout.fillWidth: true
            columns: width >= 480 ? 2 : 1
            columnSpacing: 16
            rowSpacing: 16

            // Left column: On by default
            Rectangle {
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                implicitWidth: 260
                implicitHeight: onDefaultCol.implicitHeight + 28
                radius: Theme.radiusMd
                color: Theme.surfaceContainerLow
                border.width: 1
                border.color: Theme.outlineVariant

                ColumnLayout {
                    id: onDefaultCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8

                        Rectangle {
                            Layout.preferredWidth: 8
                            Layout.preferredHeight: 8
                            implicitWidth: 8
                            implicitHeight: 8
                            radius: 4
                            color: Theme.primary
                        }

                        Txt {
                            Layout.fillWidth: true
                            text: qsTranslate("WalkthroughPage", "On by default")
                            role: "title"
                        }
                    }

                    Repeater {
                        model: walkthrough.defaultOnLabels
                        delegate: RowLayout {
                            required property string modelData
                            Layout.fillWidth: true
                            spacing: 10

                            Icon {
                                name: Icons.check
                                size: 16
                                color: Theme.primary
                            }

                            Txt {
                                Layout.fillWidth: true
                                text: modelData
                                role: "body"
                            }
                        }
                    }
                }
            }

            // Right column: Off until you turn them on
            Rectangle {
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                implicitWidth: 260
                implicitHeight: optInCol.implicitHeight + 28
                radius: Theme.radiusMd
                color: Theme.surfaceContainerLow
                border.width: 1
                border.color: Theme.outlineVariant

                ColumnLayout {
                    id: optInCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8

                        Rectangle {
                            Layout.preferredWidth: 8
                            Layout.preferredHeight: 8
                            implicitWidth: 8
                            implicitHeight: 8
                            radius: 4
                            color: "transparent"
                            border.width: 1.5
                            border.color: Theme.surfaceContentVariant
                        }

                        Txt {
                            Layout.fillWidth: true
                            text: qsTranslate("WalkthroughPage", "Off until you turn them on")
                            role: "title"
                        }
                    }

                    Repeater {
                        model: walkthrough.optInLabels
                        delegate: RowLayout {
                            required property string modelData
                            Layout.fillWidth: true
                            spacing: 10

                            Icon {
                                name: Icons.lock
                                size: 16
                                color: Theme.surfaceContentVariant
                            }

                            Txt {
                                Layout.fillWidth: true
                                text: modelData
                                role: "body"
                                color: Theme.surfaceContentVariant
                            }
                        }
                    }
                }
            }
        }

        Txt {
            Layout.fillWidth: true
            text: qsTranslate("WalkthroughPage", "Change these per phone on Home after pairing.")
            role: "caption"
            color: Theme.surfaceContentVariant
        }
    }

    // Interactive toggles when a phone IS paired
    ColumnLayout {
        Layout.fillWidth: true
        spacing: 14
        visible: walkthrough.hasPairedDevice

        Txt {
            Layout.fillWidth: true
            text: qsTranslate("WalkthroughPage", "Sharing settings for %1").arg(walkthrough.activeDeviceName || qsTranslate("WalkthroughPage", "your phone"))
            role: "label"
            color: Theme.primary
        }

        GridLayout {
            Layout.fillWidth: true
            columns: width >= 500 ? 2 : 1
            columnSpacing: 16
            rowSpacing: 16

            // Left column: On by default switches
            Rectangle {
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                implicitWidth: 260
                implicitHeight: pairedDefaultCol.implicitHeight + 28
                radius: Theme.radiusMd
                color: Theme.surfaceContainerLow
                border.width: 1
                border.color: Theme.outlineVariant

                ColumnLayout {
                    id: pairedDefaultCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    Txt {
                        Layout.fillWidth: true
                        text: qsTranslate("WalkthroughPage", "On by default")
                        role: "title"
                    }

                    Repeater {
                        model: [
                            { key: "notifications", label: qsTranslate("WalkthroughPage", "Notifications") },
                            { key: "clipboard", label: qsTranslate("WalkthroughPage", "Clipboard") },
                            { key: "files", label: qsTranslate("WalkthroughPage", "Send files") },
                            { key: "media", label: qsTranslate("WalkthroughPage", "Now playing") },
                            { key: "messages", label: qsTranslate("WalkthroughPage", "Messages") },
                            { key: "calls", label: qsTranslate("WalkthroughPage", "Calls") }
                        ]

                        delegate: RowLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: 10

                            Txt {
                                Layout.fillWidth: true
                                text: modelData.label
                                role: "body"
                            }

                            Toggle {
                                label: modelData.label
                                checked: walkthrough.isDeviceToggleOn(modelData.key)
                                onToggled: next => walkthrough.setDeviceToggleValue(modelData.key, next)
                            }
                        }
                    }
                }
            }

            // Right column: Opt-in switches
            Rectangle {
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                implicitWidth: 260
                implicitHeight: pairedOptInCol.implicitHeight + 28
                radius: Theme.radiusMd
                color: Theme.surfaceContainerLow
                border.width: 1
                border.color: Theme.outlineVariant

                ColumnLayout {
                    id: pairedOptInCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    Txt {
                        Layout.fillWidth: true
                        text: qsTranslate("WalkthroughPage", "Off until you turn them on")
                        role: "title"
                    }

                    Repeater {
                        model: [
                            { key: "pc_mirror", label: qsTranslate("WalkthroughPage", "Screen mirroring") },
                            { key: "remote_input", label: qsTranslate("WalkthroughPage", "Remote input") },
                            { key: "storage", label: qsTranslate("WalkthroughPage", "Share PC folders") }
                        ]

                        delegate: RowLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: 10

                            Txt {
                                Layout.fillWidth: true
                                text: modelData.label
                                role: "body"
                            }

                            Toggle {
                                label: modelData.label
                                checked: walkthrough.isDeviceToggleOn(modelData.key)
                                onToggled: next => walkthrough.setDeviceToggleValue(modelData.key, next)
                            }
                        }
                    }
                }
            }
        }
    }
}
