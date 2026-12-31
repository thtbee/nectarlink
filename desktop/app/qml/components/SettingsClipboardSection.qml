// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Clipboard: copy on one device, paste on another.
SettingsSection {
    id: section
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand clipboardExcludedAppsSheet

    settingsSection: "clipboard"
    iconPath: page.category("clipboard").icon
    title: page.sectionTitle("clipboard")
    subtitle: page.category("clipboard").subtitle
    groupLabel: page.groupLabelFor("clipboard")
    onePage: page.onePage
    shown: page.sectionShown("clipboard")
    isNew: page.newSections.indexOf("clipboard") >= 0
    chipKind: page.statusOf("clipboard").kind
    chipText: page.statusOf("clipboard").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("clipboard")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            rows: page.featureRows.clipboard
            onOpenPermissions: page.showSection("permissions")
        }

        ClipboardAccessCard {
            width: parent.width
            page: section.page
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.clipboard
                    title: qsTranslate("SettingsPage", "Sync clipboard")
                    description: qsTranslate("SettingsPage", "Share copied text and images with your phone and paired PCs.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Sync clipboard")
                        checked: Preferences.autoClipboard
                        onToggled: (on) => Preferences.autoClipboard = on
                    }
                }

                Divider { width: parent.width }

                ListRow {
                    width: parent.width
                    stackBelow: true
                    iconPath: StrokeIcons.history
                    title: qsTranslate("SettingsPage", "Keep trying to send to offline devices for")
                    description: qsTranslate("SettingsPage", "For Send clipboard. What you only copy doesn't wait.")
                    Segmented {
                        objectName: "offlineClipboardRetry"
                        options: [
                            { value: "never", label: qsTranslate("SettingsPage", "Never") },
                            { value: "1h", label: qsTranslate("SettingsPage", "1 hour") },
                            { value: "1d", label: qsTranslate("SettingsPage", "1 day") },
                            { value: "1w", label: qsTranslate("SettingsPage", "1 week") },
                            { value: "until_sent", label: qsTranslate("SettingsPage", "Until sent") }
                        ]
                        value: Preferences.offlineClipboardRetry
                        onPicked: (choice) => Preferences.offlineClipboardRetry = choice
                    }
                }

                Divider { width: parent.width }

                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.clipboard
                    title: qsTranslate("SettingsPage", "Clipboard follows control")
                    description: qsTranslate("SettingsPage", "When you start controlling the phone, or move the mouse into its window.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Clipboard follows control")
                        checked: Preferences.flowFollowClipboard
                        onToggled: (on) => Preferences.flowFollowClipboard = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.openExternal
                    title: qsTranslate("SettingsPage", "Suggest clipboard actions")
                    description: qsTranslate("SettingsPage", "Open links, maps, numbers and emails from phone clips.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Suggest clipboard actions")
                        checked: Preferences.suggestClipboardActions
                        onToggled: (on) => Preferences.suggestClipboardActions = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.lock
                    title: qsTranslate("SettingsPage", "Copy one-time codes")
                    description: qsTranslate("SettingsPage", "Auto-copy verification codes from texts.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Copy one-time codes")
                        checked: Preferences.autoCopyOtp
                        onToggled: (on) => Preferences.autoCopyOtp = on
                    }
                }
                Divider { width: parent.width }
                // A code copied automatically comes off the clipboard again (#744).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.lock
                    title: qsTranslate("SettingsPage", "Clear copied codes")
                    description: Qt.platform.os === "linux"
                        ? qsTranslate("SettingsPage", "Clears an automatically copied code after 45 seconds. Needs a Wayland desktop such as KDE Plasma or Sway.")
                        : qsTranslate("SettingsPage", "Clears an automatically copied code after 45 seconds.")
                    opacity: Preferences.autoCopyOtp ? 1.0 : 0.5
                    Toggle {
                        label: qsTranslate("SettingsPage", "Clear copied codes")
                        enabled: Preferences.autoCopyOtp
                        checked: Preferences.clearCopiedOtp
                        onToggled: (on) => Preferences.clearCopiedOtp = on
                    }
                }
                Divider {
                    width: parent.width
                    visible: Qt.platform.os !== "osx"
                }
                ListRow {
                    width: parent.width
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    iconPath: StrokeIcons.lock
                    title: qsTranslate("SettingsPage", "Sync copied passwords")
                    description: Qt.platform.os === "linux"
                        ? qsTranslate("SettingsPage", "For what password managers mark private. On Linux you send it yourself each time.")
                        : qsTranslate("SettingsPage", "Also sends what password managers mark private. Never kept in history. The phone clears it after a minute if Android lets it.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Sync copied passwords")
                        checked: Preferences.syncPasswords
                        onToggled: (on) => Preferences.syncPasswords = on
                    }
                }
                Divider {
                    width: parent.width
                    visible: Qt.platform.os === "linux"
                }
                ListRow {
                    objectName: "smallerCopiedPhotoPngRow"
                    width: parent.width
                    readonly property bool platformExcluded: Qt.platform.os !== "linux"
                    visible: !platformExcluded
                    iconPath: StrokeIcons.photo
                    title: qsTranslate("SettingsPage", "Smaller photos for apps that need PNG")
                    description: qsTranslate("SettingsPage", "At most 2048 px. Other apps get the original photo.")
                    Toggle {
                        objectName: "smallerCopiedPhotoPngToggle"
                        label: qsTranslate("SettingsPage", "Smaller photos for apps that need PNG")
                        checked: Preferences.smallerCopiedPhotoPng
                        onToggled: (on) => Preferences.smallerCopiedPhotoPng = on
                    }
                }
                ClipboardExcludedAppsRow {
                    width: parent.width
                    onOpenEditor: clipboardExcludedAppsSheet.load().show()
                }
            }
        }

        // Clipboard history's limits and incognito (#1240).
        Card {
            id: clipboardHistoryControls
            width: parent.width
            // Nothing is saved with history off, so its limits wait for it.
            readonly property bool historyOn: Preferences.clipboardHistory
                && Boolean(ClipboardOverlays.clipboardHistoryPolicy)
            // Timed incognito from the Shelf (#1611): the whole minutes left, or 0.
            readonly property real incognitoUntil: Boolean(page.clipboardPolicy.incognito)
                ? Number(page.clipboardPolicy.until || 0) : 0
            property real now: Date.now()
            readonly property int incognitoMinutesLeft: incognitoUntil > 0
                ? Math.max(1, Math.ceil((incognitoUntil * 1000 - now) / 60000)) : 0
            onIncognitoUntilChanged: now = Date.now()
            Timer {
                interval: 10000
                repeat: true
                running: clipboardHistoryControls.visible && clipboardHistoryControls.incognitoUntil > 0
                triggeredOnStart: true
                onTriggered: clipboardHistoryControls.now = Date.now()
            }
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "Clipboard history"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                    iconPath: StrokeIcons.eyeOff
                    title: qsTranslate("SettingsPage", "Incognito mode")
                    description: clipboardHistoryControls.incognitoMinutesLeft > 0
                        ? qsTranslate("SettingsPage", "Ends in %n min. Clips still sync.", "", clipboardHistoryControls.incognitoMinutesLeft)
                        : qsTranslate("SettingsPage", "Pause saving new clips to history on this PC. Clips still sync.")
                    Toggle {
                        objectName: "clipboardIncognito"
                        label: qsTranslate("SettingsPage", "Incognito mode")
                        enabled: clipboardHistoryControls.historyOn
                        checked: Boolean(page.clipboardPolicy.incognito)
                        onToggled: (on) => ClipboardOverlays.applyClipboardHistoryPolicy(on,
                            page.clipboardPolicy.items, page.clipboardPolicy.seconds)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                    iconPath: StrokeIcons.history
                    title: qsTranslate("SettingsPage", "Move a copied item to the top")
                    description: qsTranslate("SettingsPage", "When it's already in history. Pinned clips stay where they are.")
                    Toggle {
                        objectName: "clipboardMoveToTop"
                        label: qsTranslate("SettingsPage", "Move a copied item to the top")
                        enabled: clipboardHistoryControls.historyOn
                        checked: Preferences.clipboardMoveToTop
                        onToggled: (on) => Preferences.clipboardMoveToTop = on
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                    iconPath: StrokeIcons.clipboard
                    title: qsTranslate("SettingsPage", "Maximum saved clips")
                    description: qsTranslate("SettingsPage", "The oldest clips go first. Pinned clips don't count.")
                    Segmented {
                        objectName: "clipboardMaxItems"
                        enabled: clipboardHistoryControls.historyOn
                        options: [25, 50, 100, 250, 500].map(count => ({ value: String(count), label: String(count) }))
                        value: String(page.clipboardPolicy.items)
                        onPicked: (count) => page.pickClipboardLimits(Number(count), page.clipboardPolicy.seconds)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                    iconPath: StrokeIcons.clipboard
                    title: qsTranslate("SettingsPage", "Keep clipboard history for")
                    description: qsTranslate("SettingsPage", "Pinned clips always stay.")
                    Segmented {
                        objectName: "clipboardRetention"
                        enabled: clipboardHistoryControls.historyOn
                        options: [
                            { value: "3600", label: qsTranslate("SettingsPage", "1 hour") },
                            { value: "86400", label: qsTranslate("SettingsPage", "1 day") },
                            { value: "604800", label: qsTranslate("SettingsPage", "1 week") },
                            { value: "2592000", label: qsTranslate("SettingsPage", "30 days") },
                            { value: "0", label: qsTranslate("SettingsPage", "Forever") }
                        ]
                        value: String(page.clipboardPolicy.seconds)
                        onPicked: (seconds) => page.pickClipboardLimits(page.clipboardPolicy.items, Number(seconds))
                    }
                }
            }
        }

        // How the Shelf opens, closes and labels clips (#1239, #1344, #1280).
        Card {
            id: shelfControls
            width: parent.width
            readonly property var controls: JSON.parse(Preferences.shelfControls || "{}")
            readonly property int autoCloseDelay: [0, 5, 15, 30, 60, 300, 900].indexOf(Number(controls.autoCloseSeconds)) >= 0
                ? Number(controls.autoCloseSeconds) : 0

            function setOption(key, value) {
                const next = Object.assign({}, controls)
                next[key] = value
                Preferences.saveShelfControls(JSON.stringify(next))
            }

            Column {
                width: parent.width
                Glides {}
                Txt { text: qsTranslate("SettingsPage", "Shelf"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.clipboard
                    title: qsTranslate("SettingsPage", "Paste clip on double-click")
                    description: qsTranslate("SettingsPage", "Pastes into the active window and puts your clipboard back. Off, it only copies.")
                    Toggle {
                        objectName: "shelfPasteOnDoubleClick"
                        label: qsTranslate("SettingsPage", "Paste clip on double-click")
                        checked: shelfControls.controls.pasteOnDoubleClick !== false
                        onToggled: (on) => shelfControls.setOption("pasteOnDoubleClick", on)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.clipboard
                    title: qsTranslate("SettingsPage", "Close Shelf after copying")
                    description: qsTranslate("SettingsPage", "A pinned Shelf stays open.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Close Shelf after copying")
                        checked: Boolean(shelfControls.controls.closeOnCopy)
                        onToggled: (on) => shelfControls.setOption("closeOnCopy", on)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    stackBelow: true
                    iconPath: StrokeIcons.history
                    title: qsTranslate("SettingsPage", "Close Shelf after leaving it")
                    description: qsTranslate("SettingsPage", "How long it waits after you click away. A pinned Shelf stays open.")
                    Segmented {
                        objectName: "shelfAutoCloseDelay"
                        options: [
                            { value: "0", label: qsTranslate("SettingsPage", "Immediately") },
                            { value: "5", label: qsTranslate("SettingsPage", "5 seconds") },
                            { value: "15", label: qsTranslate("SettingsPage", "15 seconds") },
                            { value: "30", label: qsTranslate("SettingsPage", "30 seconds") },
                            { value: "60", label: qsTranslate("SettingsPage", "1 minute") },
                            { value: "300", label: qsTranslate("SettingsPage", "5 minutes") },
                            { value: "900", label: qsTranslate("SettingsPage", "15 minutes") }
                        ]
                        value: String(shelfControls.autoCloseDelay)
                        onPicked: (seconds) => shelfControls.setOption("autoCloseSeconds", Number(seconds))
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.settingsPhone
                    title: qsTranslate("SettingsPage", "Show which device each clip came from")
                    Toggle {
                        objectName: "shelfShowClipDevice"
                        label: qsTranslate("SettingsPage", "Show which device each clip came from")
                        checked: shelfControls.controls.showClipDevice !== false
                        onToggled: (on) => shelfControls.setOption("showClipDevice", on)
                    }
                }
                Divider { width: parent.width; visible: Qt.platform.os === "windows" }
                ListRow {
                    width: parent.width
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: !platformExcluded
                    iconPath: StrokeIcons.desktop
                    title: qsTranslate("SettingsPage", "Open Shelf at screen edge")
                    description: qsTranslate("SettingsPage", "On the main screen, but not over a full-screen app or game.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Open Shelf at screen edge")
                        checked: Boolean(shelfControls.controls.edgeEnabled)
                        onToggled: (on) => shelfControls.setOption("edgeEnabled", on)
                    }
                }
                Column {
                    width: parent.width
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: !platformExcluded && Boolean(shelfControls.controls.edgeEnabled)
                    ListRow {
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Screen edge")
                        Segmented {
                            options: [
                                { value: "left", label: qsTranslate("SettingsPage", "Left") },
                                { value: "right", label: qsTranslate("SettingsPage", "Right") }
                            ]
                            value: shelfControls.controls.edgeLeft ? "left" : "right"
                            onPicked: (side) => shelfControls.setOption("edgeLeft", side === "left")
                        }
                    }
                    ListRow {
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Trigger position")
                        Segmented {
                            options: [
                                { value: "0", label: qsTranslate("SettingsPage", "Top") },
                                { value: "50", label: qsTranslate("SettingsPage", "Center") },
                                { value: "100", label: qsTranslate("SettingsPage", "Bottom") }
                            ]
                            value: String(shelfControls.controls.edgeOffset)
                            onPicked: (offset) => shelfControls.setOption("edgeOffset", Number(offset))
                        }
                    }
                    ListRow {
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Trigger height")
                        Segmented {
                            options: [15, 25, 50].map(n => ({ value: String(n), label: qsTranslate("SettingsPage", "%1%").arg(n) }))
                            value: String(shelfControls.controls.edgeHeight)
                            onPicked: (height) => shelfControls.setOption("edgeHeight", Number(height))
                        }
                    }
                    ListRow {
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Trigger thickness")
                        Segmented {
                            options: [2, 4, 8].map(n => ({ value: String(n), label: qsTranslate("SettingsPage", "%1 px").arg(n) }))
                            value: String(shelfControls.controls.edgeThickness)
                            onPicked: (thickness) => shelfControls.setOption("edgeThickness", Number(thickness))
                        }
                    }
                    ListRow {
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Edge indicator")
                        Segmented {
                            options: [
                                { value: "off", label: qsTranslate("SettingsPage", "Off") },
                                { value: "neutral", label: qsTranslate("SettingsPage", "Neutral") },
                                { value: "accent", label: qsTranslate("SettingsPage", "Accent") }
                            ]
                            value: shelfControls.controls.edgeIndicator || "off"
                            onPicked: (indicator) => shelfControls.setOption("edgeIndicator", indicator)
                        }
                    }
                }
            }
        }

        // One footer with both, like every other section (#1182).
        RelatedLink {
            text: qsTranslate("SettingsPage", "Clipboard history is in")
            linkText: page.sectionTitle("storage")
            onActivated: page.showSection("storage")
            moreText: qsTranslate("SettingsPage", "Copy received files is in")
            moreLinkText: page.sectionTitle("files")
            onMoreActivated: page.showSection("files")
        }
    }
}
