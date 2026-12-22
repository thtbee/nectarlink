// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Shortcuts and rules: hotkeys and automations.
SettingsSection {
    required property Item page

    settingsSection: "shortcuts"
    iconPath: page.category("shortcuts").icon
    title: page.sectionTitle("shortcuts")
    subtitle: page.category("shortcuts").subtitle
    groupLabel: page.groupLabelFor("shortcuts")
    onePage: page.onePage
    shown: page.sectionShown("shortcuts")
    isNew: page.newSections.indexOf("shortcuts") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("shortcuts")

    SettingsBody {
        Card {
            width: parent.width
            Column {
                width: parent.width

                ListRow {
                    readonly property bool platformExcluded: !page.onMac
                    visible: !platformExcluded
                    width: parent.width
                    title: qsTranslate("SettingsPage", "Global shortcuts are unavailable on macOS.")
                }

                // Row 1: Command palette | File shelf
                Item {
                    id: shortcutsPairRow1
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    width: parent.width
                    readonly property bool splitCols: width >= 540
                    readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                    implicitHeight: splitCols
                        ? Math.max(paletteShortcutRow.implicitHeight, shelfShortcutRow.implicitHeight)
                        : (paletteShortcutRow.implicitHeight + 1 + shelfShortcutRow.implicitHeight)

                    ListRow {
                        id: paletteShortcutRow
                        // Side by side, the first on the right in a right-to-left language.
                        x: shortcutsPairRow1.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: shortcutsPairRow1.splitCols ? Math.round((parent.height - height) / 2) : 0
                        width: shortcutsPairRow1.colWidth
                        iconPath: StrokeIcons.search
                        title: qsTranslate("SettingsPage", "Command palette")
                        description: qsTranslate("SettingsPage", "Open from any app.")
                        Row {
                            spacing: 6
                            Button {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: Preferences.commandPaletteHotkey !== "Ctrl+Alt+Space"
                                variant: "text"
                                size: "sm"
                                text: qsTranslate("SettingsPage", "Reset")
                                onClicked: {
                                    paletteHotkeyInput.text = "Ctrl+Alt+Space"
                                    Preferences.commandPaletteHotkey = "Ctrl+Alt+Space"
                                }
                            }
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: 124
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHighest
                                border.width: paletteHotkeyInput.activeFocus ? 2 : 1
                                border.color: paletteHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                TextInput {
                                    id: paletteHotkeyInput
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    horizontalAlignment: TextInput.AlignHCenter
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(12)
                                    renderType: Theme.textRenderType
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    clip: true
                                    text: Preferences.commandPaletteHotkey
                                    Keys.onPressed: (event) => {
                                        const combo = page.formatKeyCombo(event)
                                        if (combo.length > 0) {
                                            text = combo
                                            Preferences.commandPaletteHotkey = combo
                                            event.accepted = true
                                        }
                                    }
                                    onEditingFinished: Preferences.commandPaletteHotkey = text.trim()
                                    Accessible.name: qsTranslate("SettingsPage", "Command palette shortcut")
                                }
                            }
                        }
                    }

                    Rectangle {
                        visible: shortcutsPairRow1.splitCols
                        x: Math.floor(parent.width / 2)
                        y: 8
                        width: 1
                        height: Math.max(24, parent.height - 16)
                        color: Theme.outlineVariant
                    }

                    Divider {
                        visible: !shortcutsPairRow1.splitCols
                        y: paletteShortcutRow.implicitHeight
                        width: parent.width
                    }

                    ListRow {
                        id: shelfShortcutRow
                        x: shortcutsPairRow1.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: shortcutsPairRow1.splitCols
                            ? Math.round((parent.height - height) / 2)
                            : (paletteShortcutRow.implicitHeight + 1)
                        width: shortcutsPairRow1.colWidth
                        iconPath: StrokeIcons.folder
                        title: qsTranslate("SettingsPage", "File shelf")
                        description: qsTranslate("SettingsPage", "Toggle screen-edge shelf.")
                        Row {
                            spacing: 6
                            Button {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: Preferences.shelfHotkey !== "Ctrl+Alt+S"
                                variant: "text"
                                size: "sm"
                                text: qsTranslate("SettingsPage", "Reset")
                                onClicked: {
                                    shelfHotkeyInput.text = "Ctrl+Alt+S"
                                    Preferences.shelfHotkey = "Ctrl+Alt+S"
                                }
                            }
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: 124
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHighest
                                border.width: shelfHotkeyInput.activeFocus ? 2 : 1
                                border.color: shelfHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                TextInput {
                                    id: shelfHotkeyInput
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    horizontalAlignment: TextInput.AlignHCenter
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(12)
                                    renderType: Theme.textRenderType
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    clip: true
                                    text: Preferences.shelfHotkey
                                    Keys.onPressed: (event) => {
                                        const combo = page.formatKeyCombo(event)
                                        if (combo.length > 0) {
                                            text = combo
                                            Preferences.shelfHotkey = combo
                                            event.accepted = true
                                        }
                                    }
                                    onEditingFinished: Preferences.shelfHotkey = text.trim()
                                    Accessible.name: qsTranslate("SettingsPage", "Shelf shortcut")
                                }
                            }
                        }
                    }
                }

                Divider { width: parent.width; visible: !page.onMac }

                // Row 2: Take photo | Scan document
                Item {
                    id: shortcutsPairRow2
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    width: parent.width
                    readonly property bool splitCols: width >= 540
                    readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                    implicitHeight: splitCols
                        ? Math.max(photoShortcutRow.implicitHeight, scanShortcutRow.implicitHeight)
                        : (photoShortcutRow.implicitHeight + 1 + scanShortcutRow.implicitHeight)

                    ListRow {
                        id: photoShortcutRow
                        // Side by side, the first on the right in a right-to-left language.
                        x: shortcutsPairRow2.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: shortcutsPairRow2.splitCols ? Math.round((parent.height - height) / 2) : 0
                        width: shortcutsPairRow2.colWidth
                        iconPath: StrokeIcons.camera
                        title: qsTranslate("SettingsPage", "Take photo")
                        description: qsTranslate("SettingsPage", "Capture and paste photo.")
                        Row {
                            spacing: 6
                            Button {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: Preferences.continuityPhotoHotkey !== "Ctrl+Alt+C"
                                variant: "text"
                                size: "sm"
                                text: qsTranslate("SettingsPage", "Reset")
                                onClicked: {
                                    photoHotkeyInput.text = "Ctrl+Alt+C"
                                    Preferences.continuityPhotoHotkey = "Ctrl+Alt+C"
                                }
                            }
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: 124
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHighest
                                border.width: photoHotkeyInput.activeFocus ? 2 : 1
                                border.color: photoHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                TextInput {
                                    id: photoHotkeyInput
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    horizontalAlignment: TextInput.AlignHCenter
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(12)
                                    renderType: Theme.textRenderType
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    clip: true
                                    text: Preferences.continuityPhotoHotkey
                                    Keys.onPressed: (event) => {
                                        const combo = page.formatKeyCombo(event)
                                        if (combo.length > 0) {
                                            text = combo
                                            Preferences.continuityPhotoHotkey = combo
                                            event.accepted = true
                                        }
                                    }
                                    onEditingFinished: Preferences.continuityPhotoHotkey = text.trim()
                                    Accessible.name: qsTranslate("SettingsPage", "Take photo shortcut")
                                }
                            }
                        }
                    }

                    Rectangle {
                        visible: shortcutsPairRow2.splitCols
                        x: Math.floor(parent.width / 2)
                        y: 8
                        width: 1
                        height: Math.max(24, parent.height - 16)
                        color: Theme.outlineVariant
                    }

                    Divider {
                        visible: !shortcutsPairRow2.splitCols
                        y: photoShortcutRow.implicitHeight
                        width: parent.width
                    }

                    ListRow {
                        id: scanShortcutRow
                        x: shortcutsPairRow2.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: shortcutsPairRow2.splitCols
                            ? Math.round((parent.height - height) / 2)
                            : (photoShortcutRow.implicitHeight + 1)
                        width: shortcutsPairRow2.colWidth
                        iconPath: Icons.scan
                        title: qsTranslate("SettingsPage", "Scan document")
                        description: qsTranslate("SettingsPage", "Scan and paste document.")
                        Row {
                            spacing: 6
                            Button {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: Preferences.continuityScanHotkey !== "Ctrl+Alt+D"
                                variant: "text"
                                size: "sm"
                                text: qsTranslate("SettingsPage", "Reset")
                                onClicked: {
                                    scanHotkeyInput.text = "Ctrl+Alt+D"
                                    Preferences.continuityScanHotkey = "Ctrl+Alt+D"
                                }
                            }
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: 124
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHighest
                                border.width: scanHotkeyInput.activeFocus ? 2 : 1
                                border.color: scanHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                TextInput {
                                    id: scanHotkeyInput
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    horizontalAlignment: TextInput.AlignHCenter
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(12)
                                    renderType: Theme.textRenderType
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    clip: true
                                    text: Preferences.continuityScanHotkey
                                    Keys.onPressed: (event) => {
                                        const combo = page.formatKeyCombo(event)
                                        if (combo.length > 0) {
                                            text = combo
                                            Preferences.continuityScanHotkey = combo
                                            event.accepted = true
                                        }
                                    }
                                    onEditingFinished: Preferences.continuityScanHotkey = text.trim()
                                    Accessible.name: qsTranslate("SettingsPage", "Scan document shortcut")
                                }
                            }
                        }
                    }
                }

                Divider { width: parent.width }

                // Types the newest one-time code (#744). Windows only for now:
                // elsewhere the shortcut's keys are still down when typing starts.
                ListRow {
                    id: typeOtpShortcutRow
                    readonly property bool supported: Qt.platform.os === "windows"
                    width: parent.width
                    iconPath: StrokeIcons.lock
                    title: qsTranslate("SettingsPage", "Type latest code")
                    description: supported
                        ? qsTranslate("SettingsPage", "Types the newest one-time code from the last 2 minutes into the field you're in. The clipboard isn't used.")
                        : qsTranslate("SettingsPage", "Typing a code with a shortcut works on Windows for now.")
                    opacity: supported ? 1.0 : 0.5
                    Row {
                        spacing: 6
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: typeOtpShortcutRow.supported && Preferences.typeOtpHotkeyOn
                                && Preferences.typeOtpHotkey !== "Ctrl+Alt+O"
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Reset")
                            onClicked: {
                                typeOtpHotkeyInput.text = "Ctrl+Alt+O"
                                Preferences.typeOtpHotkey = "Ctrl+Alt+O"
                            }
                        }
                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: typeOtpShortcutRow.supported && Preferences.typeOtpHotkeyOn
                            width: 124
                            height: 32
                            radius: Theme.radiusSm
                            color: Theme.surfaceContainerHighest
                            border.width: typeOtpHotkeyInput.activeFocus ? 2 : 1
                            border.color: typeOtpHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                            TextInput {
                                id: typeOtpHotkeyInput
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 8
                                verticalAlignment: TextInput.AlignVCenter
                                horizontalAlignment: TextInput.AlignHCenter
                                font.family: Theme.fontUi
                                font.variableAxes: Theme.fieldAxes
                                font.pixelSize: Theme.textPx(12)
                                renderType: Theme.textRenderType
                                color: Theme.surfaceContent
                                selectionColor: Theme.primaryContainer
                                selectedTextColor: Theme.primaryContainerContent
                                clip: true
                                text: Preferences.typeOtpHotkey
                                Keys.onPressed: (event) => {
                                    const combo = page.formatKeyCombo(event)
                                    if (combo.length > 0) {
                                        text = combo
                                        Preferences.typeOtpHotkey = combo
                                        event.accepted = true
                                    }
                                }
                                onEditingFinished: Preferences.typeOtpHotkey = text.trim()
                                Accessible.name: qsTranslate("SettingsPage", "Type latest code shortcut")
                            }
                        }
                        Toggle {
                            anchors.verticalCenter: parent.verticalCenter
                            label: qsTranslate("SettingsPage", "Type latest code")
                            enabled: typeOtpShortcutRow.supported
                            checked: typeOtpShortcutRow.supported && Preferences.typeOtpHotkeyOn
                            onToggled: (on) => Preferences.typeOtpHotkeyOn = on
                        }
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: Icons.bolt
                    title: qsTranslate("SettingsPage", "Trigger-action rules")
                    description: qsTranslate("SettingsPage", "Run actions when your phone connects, disconnects, moves away, or rings.")
                    Row {
                        spacing: 8
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.plus
                            text: qsTranslate("SettingsPage", "Lock PC on disconnect")
                            onClicked: Preferences.addAutomationRule("phone_disconnected", "lock_pc", "")
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.plus
                            text: qsTranslate("SettingsPage", "Lock PC when phone moves away")
                            onClicked: Preferences.addAutomationRule("phone_moved_away", "lock_pc", "")
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.plus
                            visible: !page.onMac
                            text: qsTranslate("SettingsPage", "Pause media on ring")
                            onClicked: Preferences.addAutomationRule("call_ringing", "pause_pc_media", "")
                        }
                    }
                }
                Repeater {
                    model: page.automationRuleCount
                    delegate: Column {
                        id: autoRuleDelegate
                        readonly property bool platformExcluded: page.onMac && rule.actionKind === "pause_pc_media"
                        visible: !platformExcluded
                        required property int index
                        readonly property var rule: page.automationRules[index] || ({})
                        width: parent.width
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.bolt
                            title: page.formatTrigger(autoRuleDelegate.rule.trigger) + " → " + page.formatAction(autoRuleDelegate.rule.actionKind)
                            description: autoRuleDelegate.rule.actionArg && autoRuleDelegate.rule.actionArg.length > 0
                                ? autoRuleDelegate.rule.actionArg
                                : ""
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    iconPath: Icons.trash
                                    text: qsTranslate("SettingsPage", "Remove")
                                    onClicked: Preferences.removeAutomationRule(autoRuleDelegate.rule.id)
                                }
                                Toggle {
                                    objectName: "automationRuleToggle:" + autoRuleDelegate.rule.id
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: autoRuleDelegate.rule.trigger
                                    checked: Boolean(autoRuleDelegate.rule.enabled)
                                    onToggled: (on) => Preferences.setAutomationRuleEnabled(autoRuleDelegate.rule.id, on)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
