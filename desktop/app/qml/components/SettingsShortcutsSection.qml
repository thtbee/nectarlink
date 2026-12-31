// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Shortcuts and rules: hotkeys and automations.
SettingsSection {
    id: shortcuts
    required property Item page
    required property SettingsLogic settingsLogic

    // Only Windows has these: macOS has no global shortcuts yet.
    readonly property bool besidePhone: Qt.platform.os === "windows"

    // Whether the desktop keeps the global shortcuts itself, as DesktopShortcutRows has it.
    readonly property bool keptByDesktop: {
        try { return JSON.parse(Preferences.desktopShortcutsJson || "null") !== null } catch (e) { return false }
    }

    // The saved adb commands: [{ id, name, keys }], none while adb commands are off.
    readonly property var adbSaved: {
        if (!AdbCommands.enabled)
            return []
        try { return JSON.parse(AdbCommands.saved || "[]") } catch (e) { return [] }
    }

    // The shortcuts in use other than `setting`'s, with what each does.
    function except(setting) {
        // The desktop has its own keys for these, or there are none (macOS).
        const noGlobal = page.onMac || keptByDesktop
        return [
            { setting: "commandPaletteHotkey", name: qsTranslate("SettingsPage", "Command palette"), off: noGlobal },
            { setting: "shelfHotkey", name: qsTranslate("SettingsPage", "Shelf"), off: noGlobal },
            { setting: "continuityPhotoHotkey", name: qsTranslate("SettingsPage", "Take photo"), off: noGlobal },
            { setting: "continuityScanHotkey", name: qsTranslate("SettingsPage", "Scan document"), off: noGlobal },
            { setting: "typeOtpHotkey", name: qsTranslate("SettingsPage", "Type latest code"), off: noGlobal || !Preferences.typeOtpHotkeyOn },
            { setting: "lockPhoneHotkey", name: qsTranslate("SettingsPage", "Lock phone"), off: noGlobal },
            { setting: "besideSwitchHotkey", name: qsTranslate("SettingsPage", "Mouse to the phone and back"), off: noGlobal || !besidePhone },
            { setting: "besideLeftHotkey", name: qsTranslate("SettingsPage", "Beside this PC: left"), off: noGlobal || !besidePhone },
            { setting: "besideRightHotkey", name: qsTranslate("SettingsPage", "Beside this PC: right"), off: noGlobal || !besidePhone },
            { setting: "besideTopHotkey", name: qsTranslate("SettingsPage", "Beside this PC: top"), off: noGlobal || !besidePhone },
            { setting: "mouseStaysHotkey", name: qsTranslate("SettingsPage", "Keep the mouse on this PC"), off: noGlobal || !besidePhone },
            { setting: "mirrorBackHotkey", name: qsTranslate("SettingsPage", "Back on the phone") },
            { setting: "mirrorHomeHotkey", name: qsTranslate("SettingsPage", "Home on the phone") },
            { setting: "mirrorRecentsHotkey", name: qsTranslate("SettingsPage", "Recent apps on the phone") },
            { setting: "mirrorNotificationsHotkey", name: qsTranslate("SettingsPage", "Notifications on the phone") }
        ].filter((s) => s.setting !== setting && !s.off).map((s) => ({ name: s.name, keys: Preferences[s.setting] }))
            .concat(noGlobal ? [] : adbSaved.filter((s) => s.keys && s.id !== setting))
    }

    // The same for one that works in the phone's windows, with what those have already.
    function exceptInWindows(setting) {
        return except(setting).concat([
            { name: qsTranslate("PcScreenWindow", "Copy screenshot"), keys: "Ctrl+Shift+C" },
            { name: qsTranslate("SettingsPage", "Toolbar in mirroring and app windows"), keys: "Ctrl+Shift+T" }
        ])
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
                    title: qsTranslate("SettingsPage", "No global shortcuts on macOS yet.")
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
                        ? qsTranslate("SettingsPage", "Types the newest one-time code from the last 2 minutes where you're typing. The clipboard isn't used.")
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
                    description: qsTranslate("SettingsPage", "Goes straight to the device it was on last, without the screen edge.")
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
                    description: qsTranslate("SettingsPage", "Turns the devices on the left on or off.")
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
                    description: qsTranslate("SettingsPage", "Turns the devices on the right on or off.")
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
                    description: qsTranslate("SettingsPage", "Turns the devices at the top on or off.")
                    setting: "besideTopHotkey"
                    label: qsTranslate("SettingsPage", "Beside this PC: top shortcut")
                    others: shortcuts.except("besideTopHotkey")
                }
                Divider { width: parent.width; visible: shortcuts.besidePhone }
                ShortcutRow {
                    readonly property bool platformExcluded: !shortcuts.besidePhone
                    visible: !platformExcluded
                    width: parent.width
                    iconPath: StrokeIcons.desktop
                    title: qsTranslate("SettingsPage", "Keep the mouse on this PC")
                    description: qsTranslate("SettingsPage", "Press it again to let the mouse go over.")
                    setting: "mouseStaysHotkey"
                    label: qsTranslate("SettingsPage", "Keep the mouse on this PC shortcut")
                    others: shortcuts.except("mouseStaysHotkey")
                }
            }
        }

        // Saved adb commands (#1878), while there are any.
        Card {
            objectName: "adbShortcuts"
            readonly property bool platformExcluded: page.onMac
            visible: !platformExcluded && shortcuts.adbSaved.length > 0
            width: parent.width
            AdbShortcutRows {
                width: parent.width
                saved: shortcuts.adbSaved
                desktop: desktopShortcuts.desktop
                others: shortcuts.except
            }
        }

        // The phone's own buttons (#1857), only while one of its windows has the
        // keyboard: on every system, and none has keys until they're set.
        Card {
            objectName: "mirrorShortcuts"
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.phone
                    title: qsTranslate("SettingsPage", "In the phone's screen and app windows")
                    newKey: "mirror-shortcuts"
                    description: qsTranslate("SettingsPage", "These work while one of those windows has the keyboard. To use a mouse button, give it the same keys in the mouse's own software.")
                }
                ShortcutRow {
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "Back on the phone")
                    setting: "mirrorBackHotkey"
                    label: title
                    others: shortcuts.exceptInWindows("mirrorBackHotkey")
                }
                ShortcutRow {
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "Home on the phone")
                    setting: "mirrorHomeHotkey"
                    label: title
                    others: shortcuts.exceptInWindows("mirrorHomeHotkey")
                }
                ShortcutRow {
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "Recent apps on the phone")
                    description: qsTranslate("SettingsPage", "In the phone's screen only.")
                    setting: "mirrorRecentsHotkey"
                    label: title
                    others: shortcuts.exceptInWindows("mirrorRecentsHotkey")
                }
                ShortcutRow {
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "Notifications on the phone")
                    description: qsTranslate("SettingsPage", "In the phone's screen only.")
                    setting: "mirrorNotificationsHotkey"
                    label: title
                    others: shortcuts.exceptInWindows("mirrorNotificationsHotkey")
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                ListRow {
                    id: rulesRow
                    width: parent.width
                    iconPath: Icons.bolt
                    title: qsTranslate("SettingsPage", "Automations")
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
                    model: SyncModel { rows: page.automationRules.map(r => r.id) }
                    delegate: Column {
                        id: autoRuleDelegate
                        readonly property bool platformExcluded: page.onMac && rule.actionKind === "pause_pc_media"
                        visible: !platformExcluded
                        required property string rid
                        readonly property var rule: page.automationRules.find(r => r.id === rid) || ({})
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
                                ? qsTranslate("SettingsPage", "This desktop doesn't tell whether someone is at the PC, so this rule can't lock it. Use Lock PC on disconnect.") : asleepNote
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
