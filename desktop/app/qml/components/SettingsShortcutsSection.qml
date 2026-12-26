// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Shortcuts and rules: hotkeys and automations.
SettingsSection {
    id: shortcuts
    required property Item page
    required property SettingsLogic settingsLogic

    // Only Windows moves its mouse to a phone beside it so far.
    readonly property bool besidePhone: Qt.platform.os === "windows"

    // The shortcuts in use other than `setting`'s, with what each does.
    function except(setting) {
        return [
            { setting: "commandPaletteHotkey", name: qsTranslate("SettingsPage", "Command palette") },
            { setting: "shelfHotkey", name: qsTranslate("SettingsPage", "Shelf") },
            { setting: "continuityPhotoHotkey", name: qsTranslate("SettingsPage", "Take photo") },
            { setting: "continuityScanHotkey", name: qsTranslate("SettingsPage", "Scan document") },
            { setting: "typeOtpHotkey", name: qsTranslate("SettingsPage", "Type latest code"), off: !Preferences.typeOtpHotkeyOn },
            { setting: "lockPhoneHotkey", name: qsTranslate("SettingsPage", "Lock phone") },
            { setting: "besideSwitchHotkey", name: qsTranslate("SettingsPage", "Mouse to the phone and back"), off: !besidePhone },
            { setting: "besideLeftHotkey", name: qsTranslate("SettingsPage", "Beside this PC: left"), off: !besidePhone },
            { setting: "besideRightHotkey", name: qsTranslate("SettingsPage", "Beside this PC: right"), off: !besidePhone },
            { setting: "besideTopHotkey", name: qsTranslate("SettingsPage", "Beside this PC: top"), off: !besidePhone }
        ].filter((s) => s.setting !== setting && !s.off).map((s) => ({ name: s.name, keys: Preferences[s.setting] }))
    }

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

                DesktopShortcutRows {
                    id: desktopShortcuts
                    width: parent.width
                }

                // Row 1: Command palette | File shelf
                Item {
                    id: shortcutsPairRow1
                    readonly property bool platformExcluded: page.onMac || desktopShortcuts.shown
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
                        reason: paletteHotkey.problem
                        HotkeyField {
                            id: paletteHotkey
                            objectName: "paletteHotkey"
                            value: Preferences.commandPaletteHotkey
                            fallback: "Ctrl+Alt+Space"
                            label: qsTranslate("SettingsPage", "Command palette shortcut")
                            others: shortcuts.except("commandPaletteHotkey")
                            onRecorded: (keys) => Preferences.commandPaletteHotkey = keys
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
                        title: qsTranslate("SettingsPage", "Shelf")
                        description: qsTranslate("SettingsPage", "Toggle screen-edge shelf.")
                        reason: shelfHotkey.problem
                        HotkeyField {
                            id: shelfHotkey
                            objectName: "shelfHotkey"
                            value: Preferences.shelfHotkey
                            fallback: "Ctrl+Alt+S"
                            label: qsTranslate("SettingsPage", "Shelf shortcut")
                            others: shortcuts.except("shelfHotkey")
                            onRecorded: (keys) => Preferences.shelfHotkey = keys
                        }
                    }
                }

                Divider { width: parent.width; visible: !shortcutsPairRow1.platformExcluded }

                // Row 2: Take photo | Scan document
                Item {
                    id: shortcutsPairRow2
                    readonly property bool platformExcluded: page.onMac || desktopShortcuts.shown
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
                        reason: photoHotkey.problem
                        HotkeyField {
                            id: photoHotkey
                            objectName: "photoHotkey"
                            value: Preferences.continuityPhotoHotkey
                            fallback: "Ctrl+Alt+C"
                            label: qsTranslate("SettingsPage", "Take photo shortcut")
                            others: shortcuts.except("continuityPhotoHotkey")
                            onRecorded: (keys) => Preferences.continuityPhotoHotkey = keys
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
                        reason: scanHotkey.problem
                        HotkeyField {
                            id: scanHotkey
                            objectName: "scanHotkey"
                            value: Preferences.continuityScanHotkey
                            fallback: "Ctrl+Alt+D"
                            label: qsTranslate("SettingsPage", "Scan document shortcut")
                            others: shortcuts.except("continuityScanHotkey")
                            onRecorded: (keys) => Preferences.continuityScanHotkey = keys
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
                    reason: typeOtpHotkey.visible ? typeOtpHotkey.problem : ""
                    Row {
                        spacing: 6
                        HotkeyField {
                            id: typeOtpHotkey
                            objectName: "typeOtpHotkey"
                            anchors.verticalCenter: parent.verticalCenter
                            visible: typeOtpShortcutRow.supported && Preferences.typeOtpHotkeyOn
                            value: Preferences.typeOtpHotkey
                            fallback: "Ctrl+Alt+O"
                            label: qsTranslate("SettingsPage", "Type latest code shortcut")
                            others: shortcuts.except("typeOtpHotkey")
                            onRecorded: (keys) => Preferences.typeOtpHotkey = keys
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

        // The phone beside the PC (#1411, #1633): none has keys until they're set.
        Card {
            id: besideShortcuts
            readonly property bool platformExcluded: page.onMac || desktopShortcuts.shown
            visible: !platformExcluded
            width: parent.width
            Column {
                width: parent.width
                ShortcutRow {
                    width: parent.width
                    iconPath: StrokeIcons.lock
                    title: qsTranslate("SettingsPage", "Lock phone")
                    description: qsTranslate("SettingsPage", "Works from any app.")
                    setting: "lockPhoneHotkey"
                    label: qsTranslate("SettingsPage", "Lock phone shortcut")
                    others: shortcuts.except("lockPhoneHotkey")
                }
                Divider { width: parent.width; visible: shortcuts.besidePhone }
                ShortcutRow {
                    readonly property bool platformExcluded: !shortcuts.besidePhone
                    visible: !platformExcluded
                    width: parent.width
                    iconPath: StrokeIcons.settingsPointer
                    title: qsTranslate("SettingsPage", "Mouse to the phone and back")
                    description: qsTranslate("SettingsPage", "Goes straight to the phone beside this PC, without the screen edge.")
                    setting: "besideSwitchHotkey"
                    label: qsTranslate("SettingsPage", "Mouse to the phone and back shortcut")
                    others: shortcuts.except("besideSwitchHotkey")
                }
                Divider { width: parent.width; visible: shortcuts.besidePhone }
                ShortcutRow {
                    readonly property bool platformExcluded: !shortcuts.besidePhone
                    visible: !platformExcluded
                    width: parent.width
                    iconPath: StrokeIcons.desktop
                    title: qsTranslate("SettingsPage", "Beside this PC: left")
                    description: qsTranslate("SettingsPage", "Turns the left edge on or off.")
                    setting: "besideLeftHotkey"
                    label: qsTranslate("SettingsPage", "Beside this PC: left shortcut")
                    others: shortcuts.except("besideLeftHotkey")
                }
                ShortcutRow {
                    readonly property bool platformExcluded: !shortcuts.besidePhone
                    visible: !platformExcluded
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "Beside this PC: right")
                    description: qsTranslate("SettingsPage", "Turns the right edge on or off.")
                    setting: "besideRightHotkey"
                    label: qsTranslate("SettingsPage", "Beside this PC: right shortcut")
                    others: shortcuts.except("besideRightHotkey")
                }
                ShortcutRow {
                    readonly property bool platformExcluded: !shortcuts.besidePhone
                    visible: !platformExcluded
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "Beside this PC: top")
                    description: qsTranslate("SettingsPage", "Turns the top edge on or off.")
                    setting: "besideTopHotkey"
                    label: qsTranslate("SettingsPage", "Beside this PC: top shortcut")
                    others: shortcuts.except("besideTopHotkey")
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    id: rulesRow
                    width: parent.width
                    iconPath: Icons.bolt
                    title: qsTranslate("SettingsPage", "Trigger-action rules")
                    description: qsTranslate("SettingsPage", "Run actions when your phone connects, disconnects, moves away, or rings.")
                    Flow {
                        objectName: "ruleButtons"
                        width: rulesRow.fullRoom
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
                        // The arrow points the way the line reads.
                        readonly property string ruleTitle: page.formatTrigger(rule.trigger)
                            + (Theme.arabic ? " ← " : " → ")
                            + page.formatAction(rule.actionKind)
                        width: parent.width
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.bolt
                            title: autoRuleDelegate.ruleTitle
                            description: autoRuleDelegate.rule.actionKind === "deck_tile" ? ruleEditor.tileName(autoRuleDelegate.rule.actionArg)
                                : autoRuleDelegate.rule.actionKind === "adb_command" ? ruleEditor.adbCommandName(autoRuleDelegate.rule.actionArg)
                                : autoRuleDelegate.rule.actionArg && autoRuleDelegate.rule.actionArg.length > 0
                                ? autoRuleDelegate.rule.actionArg
                                : ""
                            reason: autoRuleDelegate.rule.actionKind === "adb_command" && !AdbCommands.enabled
                                ? qsTranslate("SettingsPage", "adb commands are off in Connection, so this rule does nothing.")
                                : page.active && autoRuleDelegate.rule.actionKind === "lock_pc"
                                && (autoRuleDelegate.rule.trigger === "phone_moved_away" || autoRuleDelegate.rule.trigger === "phone_walked_away")
                                && !Preferences.canTellIfUsed()
                                ? qsTranslate("SettingsPage", "This desktop environment doesn't report whether someone is using the PC, so this rule can't lock it. Use Lock PC on disconnect instead.") : asleepNote
                            reasonMuted: asleepNote.length > 0
                            readonly property string asleepNote: ruleEditor.sleepNote(autoRuleDelegate.rule.trigger || "", autoRuleDelegate.rule.device || "")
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
                                    label: autoRuleDelegate.ruleTitle
                                    checked: Boolean(autoRuleDelegate.rule.enabled)
                                    onToggled: (on) => Preferences.setAutomationRuleEnabled(autoRuleDelegate.rule.id, on)
                                }
                            }
                        }
                        AutomationRulePhone {
                            width: parent.width
                            rule: autoRuleDelegate.rule
                            devices: settingsLogic.devices
                            onPicked: (device) => Preferences.setAutomationRuleDevice(autoRuleDelegate.rule.id, device)
                        }
                    }
                }
                AutomationRuleEditor {
                    id: ruleEditor
                    width: parent.width
                    settingsPage: page
                    devices: settingsLogic.devices
                }
            }
        }
    }
}
