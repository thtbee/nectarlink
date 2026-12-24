// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The Second screen options, shared by the page and Settings so both read and
// write the same per-device settings. It talks only to the `SecondScreen`
// singleton: no network or file logic lives in QML.
Column {
    id: options

    signal settingsRequested(string target)

    readonly property var settings: {
        try { return JSON.parse(SecondScreen.deviceSettingsJson) } catch (e) { return ({}) }
    }
    readonly property bool phoneControlled: SecondScreen.active === true && SecondScreen.origin === "phone"
    readonly property bool controlsEnabled: !options.phoneControlled
    readonly property bool extendAvailable: SecondScreen.virtualDisplayStatus === "available"

    function backupErrorText(code) {
        switch (code) {
        case "import_failed": return qsTr("Could not read the backup file.")
        case "export_failed": return qsTr("Could not save the backup file.")
        case "invalid_backup":
        case "wrong_format":
        case "invalid_schema":
            return qsTr("This file is not a valid Second screen backup.")
        case "newer_schema": return qsTr("This backup was made by a newer version of NectarLink.")
        case "too_large": return qsTr("This backup file is too large.")
        case "invalid_path": return qsTr("Choose a valid file.")
        case "save_failed": return qsTr("Could not save settings.")
        default: return ""
        }
    }

    // Display (D4)
    Card {
        width: parent.width
        padding: 16

        Column {
            width: parent.width
            spacing: Theme.gutter

            Txt { width: parent.width; role: "title"; text: qsTr("Display") }

            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: options.extendAvailable
                    ? qsTr("Creates a separate virtual monitor shaped like the phone.")
                    : SecondScreen.virtualDisplayStatus === "unsupported"
                        ? qsTr("Extend needs the Virtual Display Driver, which is only available on Windows.")
                        : qsTr("Second screen needs the free Virtual Display Driver. Install it once to use it.")
            }

            Row {
                spacing: Theme.space(2)
                visible: !options.extendAvailable && SecondScreen.virtualDisplayStatus !== "unsupported"
                Button {
                    text: qsTr("Install the virtual display driver…")
                    enabled: options.controlsEnabled
                    onClicked: virtualDisplayGuide.open()
                }
            }

            Row {
                spacing: Theme.space(2)
                visible: options.extendAvailable
                Button {
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Remove virtual display")
                    enabled: options.controlsEnabled
                    onClicked: SecondScreen.removeVirtualDisplay()
                }
            }

            Txt {
                width: parent.width
                visible: options.extendAvailable
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Uninstall the Virtual Display Driver before a major GPU driver update: leaving it installed can cause a black screen.")
            }

            ListRow {
                width: parent.width
                iconPath: Icons.resize
                title: qsTr("Resolution")
                Segmented {
                    enabled: options.controlsEnabled
                    options: [
                        { value: "fit", label: qsTr("Fit phone") },
                        { value: "native", label: qsTr("Native") },
                        { value: "scaled", label: qsTr("Scaled") }
                    ]
                    value: options.settings.resolution || "fit"
                    onPicked: (value) => SecondScreen.setResolution(value)
                }
            }

            ListRow {
                width: parent.width
                visible: (options.settings.resolution || "fit") === "scaled"
                iconPath: Icons.resize
                title: qsTr("Scale")
                description: qsTr("%1%").arg(options.settings.scalePct || 100)
                ValueSlider {
                    width: 200
                    from: 25
                    to: 200
                    step: 5
                    value: options.settings.scalePct || 100
                    label: qsTr("Scale")
                    valueText: qsTr("%1%").arg(options.settings.scalePct || 100)
                    onMoved: (v) => SecondScreen.setScalePct(v)
                }
            }

            Divider { width: parent.width }

            ListRow {
                width: parent.width
                iconPath: Icons.rotate
                title: qsTr("Orientation")
                Segmented {
                    enabled: options.controlsEnabled
                    options: [
                        { value: "auto", label: qsTr("Auto") },
                        { value: "portrait", label: qsTr("Portrait") },
                        { value: "landscape", label: qsTr("Landscape") }
                    ]
                    value: options.settings.orientation || "auto"
                    onPicked: (value) => SecondScreen.setOrientation(value)
                }
            }

            ListRow {
                width: parent.width
                iconPath: Icons.rotate
                title: qsTr("Rotate now")
                description: qsTr("Turn the phone’s view a quarter turn.")
                Button {
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Rotate")
                    enabled: SecondScreen.active && !options.phoneControlled
                    onClicked: SecondScreen.rotate()
                }
            }

            Divider { width: parent.width }

            // The virtual monitor is removed when the session ends, unless the
            // user keeps it on purpose.
            ListRow {
                width: parent.width
                iconPath: Icons.window
                title: qsTr("Remove virtual display when done")
                description: qsTr("Delete the extra monitor when the session stops. Leave it on to keep the display for next time.")
                Toggle {
                    enabled: options.controlsEnabled
                    label: qsTr("Remove virtual display when done")
                    checked: !!options.settings.removeVirtualDisplay
                    onToggled: SecondScreen.setRemoveVirtualDisplay(checked)
                }
            }
        }
    }

    // Video (D5)
    Card {
        width: parent.width
        padding: 16

        Column {
            width: parent.width
            spacing: Theme.gutter

            Txt { width: parent.width; role: "title"; text: qsTr("Video") }

            ListRow {
                width: parent.width
                iconPath: Icons.signal
                title: qsTr("Frame rate")
                description: qsTr("120 fps falls back to 60 when the phone or this PC can’t keep up.")
                Segmented {
                    enabled: options.controlsEnabled
                    options: [
                        { value: "30", label: qsTr("30 fps") },
                        { value: "60", label: qsTr("60 fps") },
                        { value: "120", label: qsTr("120 fps") }
                    ]
                    value: String(options.settings.fps || 60)
                    onPicked: (value) => SecondScreen.setFps(Number(value))
                }
            }

            Divider { width: parent.width }

            ListRow {
                width: parent.width
                iconPath: Icons.sparkle
                title: qsTr("Quality")
                Segmented {
                    enabled: options.controlsEnabled
                    options: [
                        { value: "smoother", label: qsTr("Smoother") },
                        { value: "balanced", label: qsTr("Balanced") },
                        { value: "sharper", label: qsTr("Sharper") }
                    ]
                    value: options.settings.quality || "balanced"
                    onPicked: (value) => SecondScreen.setQuality(value)
                }
            }
        }
    }

    // Input (D6)
    Card {
        width: parent.width
        padding: 16

        Column {
            width: parent.width
            spacing: Theme.gutter

            Txt { width: parent.width; role: "title"; text: qsTr("Input") }

            Txt {
                width: parent.width
                visible: !SecondScreen.inputAllowed
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Input is off for this phone. Allow control in Settings › Devices to use touch and pen.")
            }

            Row {
                visible: !SecondScreen.inputAllowed
                spacing: Theme.space(2)
                Button {
                    text: qsTr("Open device settings")
                    onClicked: options.settingsRequested("settings:devices")
                }
            }

            ListRow {
                width: parent.width
                iconPath: Icons.toggleOn
                title: qsTr("Touch as mouse")
                description: qsTr("Use touch on the phone to control this PC.")
                Toggle {
                    enabled: options.controlsEnabled && SecondScreen.inputAllowed === true
                    label: qsTr("Touch as mouse")
                    checked: !!options.settings.touch
                    onToggled: SecondScreen.setTouch(checked)
                }
            }

            Divider { width: parent.width }

            ListRow {
                width: parent.width
                iconPath: Icons.mark
                title: qsTr("Pen pressure")
                description: qsTr("Send pen pressure and tilt when supported.")
                Toggle {
                    enabled: options.controlsEnabled && SecondScreen.inputAllowed === true
                    label: qsTr("Pen pressure")
                    checked: !!options.settings.pen
                    onToggled: SecondScreen.setPen(checked)
                }
            }

            Divider { width: parent.width }

            ListRow {
                width: parent.width
                iconPath: Icons.toggleOn
                title: qsTr("PC cursor on phone")
                description: qsTr("Show this PC’s cursor in the phone view.")
                Toggle {
                    enabled: options.controlsEnabled && SecondScreen.inputAllowed === true
                    label: qsTr("PC cursor on phone")
                    checked: !!options.settings.cursor
                    onToggled: SecondScreen.setCursor(checked)
                }
            }

            Divider { width: parent.width }

            ListRow {
                width: parent.width
                iconPath: Icons.phone
                title: qsTr("Keep phone awake")
                description: qsTr("Keep the phone screen on while Second screen is active.")
                Toggle {
                    enabled: options.controlsEnabled
                    label: qsTr("Keep phone awake")
                    checked: !!options.settings.stayAwake
                    onToggled: SecondScreen.setStayAwake(checked)
                }
            }
        }
    }

    // Backup (D7)
    Card {
        width: parent.width
        padding: 16

        Column {
            width: parent.width
            spacing: Theme.gutter

            Txt { width: parent.width; role: "title"; text: qsTr("Backup") }
            Txt { width: parent.width; role: "body"; muted: true; wrapMode: Text.WordWrap; text: qsTr("Export or import Second screen settings for this phone. No device names, IDs, or keys are included.") }

            Row {
                spacing: Theme.space(2)
                Button {
                    text: qsTr("Export")
                    enabled: (SecondScreen.deviceId || "").length > 0
                    onClicked: exportDialog.open()
                }
                Button {
                    text: qsTr("Import")
                    enabled: (SecondScreen.deviceId || "").length > 0
                    onClicked: importDialog.open()
                }
            }

            Txt {
                width: parent.width
                visible: text.length > 0
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: options.backupErrorText(SecondScreen.statusCode || "")
            }
        }
    }

    Sheet {
        id: virtualDisplayGuide
        parent: options.Window.window ? options.Window.window.contentItem : options
        anchors.fill: parent
        cardWidth: 480
        Column {
            width: parent.width
            spacing: 16

            Txt {
                width: parent.width
                role: "headline"
                wrapMode: Text.WordWrap
                text: qsTr("Virtual display driver")
            }
            Txt {
                width: parent.width
                role: "body"
                wrapMode: Text.WordWrap
                text: qsTr("Second screen needs MikeTheTech’s Virtual Display Driver (MttVDD). It is free, open source and signed. NectarLink never installs it without asking.")
            }
            Txt {
                width: parent.width
                role: "body"
                wrapMode: Text.WordWrap
                text: qsTr("1. Open the official release page.\n2. Download the signed installer for your PC.\n3. Run it and approve the administrator prompt.\n4. Return here and start Second screen.")
            }
            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Only run the installer from the official release page. Uninstall the driver before a major GPU driver update: leaving it installed can cause a black screen.")
            }
            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("Virtual Display Driver by MikeTheTech, MIT licence.")
            }
            Row {
                spacing: Theme.space(2)
                Button {
                    text: qsTr("Open the signed installer page")
                    onClicked: SecondScreen.openVddDownload()
                }
                Button {
                    variant: "text"
                    text: qsTr("Close")
                    onClicked: virtualDisplayGuide.close()
                }
            }
        }
    }

    FileDialog {
        id: exportDialog
        title: qsTr("Export Second screen settings")
        fileMode: FileDialog.SaveFile
        nameFilters: [qsTr("JSON files (*.json)")]
        defaultSuffix: "json"
        onAccepted: SecondScreen.exportTo(selectedFile)
    }

    FileDialog {
        id: importDialog
        title: qsTr("Import Second screen settings")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("JSON files (*.json)")]
        onAccepted: SecondScreen.importFrom(selectedFile)
    }
}
