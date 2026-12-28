// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Screen: mirroring, app windows and sharing this PC.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property Component screenExtra

    settingsSection: "screen"
    iconPath: page.category("screen").icon
    title: page.sectionTitle("screen")
    subtitle: page.category("screen").subtitle
    groupLabel: page.groupLabelFor("screen")
    onePage: page.onePage
    shown: page.sectionShown("screen")
    isNew: page.newSections.indexOf("screen") >= 0
    chipKind: page.statusOf("screen").kind
    chipText: page.statusOf("screen").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("screen")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            rows: page.featureRows.screen
            extra: screenExtra
            extraKinds: ["phone", "tablet"]
            onOpenPermissions: page.showSection("permissions")
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "Phone screen on this PC"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.mirror
                    title: qsTranslate("SettingsPage", "Mirror quality")
                    description: Preferences.mirrorQuality === "sharper"
                        ? qsTranslate("SettingsPage", "The phone's full resolution. Uses more of its battery, and needs good Wi-Fi or USB and a GPU on this PC.")
                        : Preferences.mirrorQuality === "smoother"
                        ? qsTranslate("SettingsPage", "A softer picture that holds up better on weak Wi-Fi.")
                        : Preferences.mirrorQuality === "adaptive"
                        ? qsTranslate("SettingsPage", "Starts at Balanced and lowers the picture while this PC can't keep up, then goes back up once it can.")
                        : qsTranslate("SettingsPage", "For the phone's screen and app windows, from the next time you open them.")
                    Segmented {
                        options: [
                            { value: "balanced", label: qsTranslate("SettingsPage", "Balanced") },
                            { value: "sharper", label: qsTranslate("SettingsPage", "Sharper") },
                            { value: "smoother", label: qsTranslate("SettingsPage", "Smoother") },
                            { value: "adaptive", label: qsTranslate("SettingsPage", "Adaptive") }
                        ]
                        value: Preferences.mirrorQuality
                        onPicked: (value) => Preferences.mirrorQuality = value
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.bolt
                    title: qsTranslate("SettingsPage", "Frame rate")
                    newKey: "frame-rate"
                    description: Preferences.mirrorFps > 60
                        ? qsTranslate("SettingsPage", "Smoother motion where the phone's screen refreshes that fast. Uses more battery, Wi-Fi and PC.")
                        : Preferences.mirrorFps < 60
                        ? qsTranslate("SettingsPage", "Half the frames: easier on the phone's battery and weak Wi-Fi.")
                        : qsTranslate("SettingsPage", "For the phone's screen and app windows, from the next time you open them.")
                    Segmented {
                        options: [
                            { value: "30", label: "30" },
                            { value: "60", label: "60" },
                            { value: "90", label: "90" },
                            { value: "120", label: "120" }
                        ]
                        value: String(Preferences.mirrorFps)
                        onPicked: (value) => Preferences.mirrorFps = parseInt(value)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.keyboard
                    title: qsTranslate("SettingsPage", "Enter sends messages")
                    description: Format.withKeys(qsTranslate("SettingsPage", "When you type on the phone from this PC, Enter presses the app's Send and Shift+Enter or Ctrl+Enter makes a new line. Needs Assist on the phone."))
                    Toggle {
                        label: qsTranslate("SettingsPage", "Enter sends messages")
                        checked: Preferences.enterSends
                        onToggled: (on) => Preferences.enterSends = on
                    }
                }

                Divider { width: parent.width }

                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.settingsPointer
                    title: qsTranslate("SettingsPage", "Right-click is a long press")
                    description: qsTranslate("SettingsPage", "In mirroring and app windows, right-click holds a finger down, for menus and selecting. Esc is Back. Shift+click is a long press either way.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Right-click is a long press")
                        checked: Preferences.rightClickLongPress
                        onToggled: (on) => Preferences.rightClickLongPress = on
                    }
                }

                Divider { width: parent.width }

                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.eyeOff
                    title: qsTranslate("SettingsPage", "Toolbar in mirroring and app windows")
                    description: Format.withKeys(qsTranslate("SettingsPage", "Shows when the pointer is near the top of the window. Off, Ctrl+Shift+T in a window shows it again."))
                    Toggle {
                        label: qsTranslate("SettingsPage", "Toolbar in mirroring and app windows")
                        checked: !Preferences.hideMirrorToolbar
                        onToggled: (on) => Preferences.hideMirrorToolbar = !on
                    }
                }
                // #729: a row, a side bar, or a compact row with More.
                ListRow {
                    id: toolbarLayoutRow
                    width: parent.width
                    visible: !Preferences.hideMirrorToolbar
                    iconPath: StrokeIcons.more
                    title: qsTranslate("SettingsPage", "Toolbar layout")
                    newKey: "toolbar-layout"
                    description: qsTranslate("SettingsPage", "Top bar and Compact keep the most used buttons in one row and the rest behind More. Side bar shows them all, down the window's left or right edge. A right-click on the toolbar changes it too.")
                    Segmented {
                        maxWidth: toolbarLayoutRow.width
                        options: [
                            { value: "top", label: qsTranslate("SettingsPage", "Top bar") },
                            { value: "side", label: qsTranslate("SettingsPage", "Side bar") },
                            { value: "compact", label: qsTranslate("SettingsPage", "Compact") }
                        ]
                        value: Preferences.mirrorToolbarLayout === "side" || Preferences.mirrorToolbarLayout === "compact"
                            ? Preferences.mirrorToolbarLayout : "top"
                        onPicked: (val) => Preferences.mirrorToolbarLayout = val
                    }
                }
                ListRow {
                    width: parent.width
                    visible: !Preferences.hideMirrorToolbar
                    iconPath: StrokeIcons.window
                    title: qsTranslate("SettingsPage", "Toolbar beside the picture")
                    newKey: "toolbar-beside"
                    description: qsTranslate("SettingsPage", "Gives the toolbar a strip of the window beside the phone's picture, so it never covers the app. The window grows to make room for it.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Toolbar beside the picture")
                        checked: Preferences.mirrorToolbarOutside
                        onToggled: (on) => Preferences.mirrorToolbarOutside = on
                    }
                }
            }
        }

        Card {
            width: parent.width
            // Exclude the whole card from search on Mac. A row also inherits
            // visibility from the folded section, so it cannot drive its card.
            readonly property bool platformExcluded: page.onMac
            visible: !platformExcluded
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "This PC's screen on your phones"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    id: pcScreenResolutionRow
                    width: parent.width
                    iconPath: Icons.desktop
                    title: qsTranslate("SettingsPage", "Resolution")
                    description: qsTranslate("SettingsPage", "Use the phone's settings or set the quality here for the next stream.")
                    Segmented {
                        maxWidth: pcScreenResolutionRow.width
                        options: [
                            { value: "0", label: qsTranslate("SettingsPage", "Follow phone") },
                            { value: "480", label: "480p" },
                            { value: "720", label: "720p" },
                            { value: "1080", label: "1080p" },
                            { value: "1440", label: "1440p" }
                        ]
                        value: String(Preferences.pcScreenResolution)
                        onPicked: (value) => Preferences.pcScreenResolution = Number(value)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    id: pcScreenFpsRow
                    // Its title is the mirroring one's too, so links and search need a name.
                    objectName: "pc-screen-frame-rate"
                    width: parent.width
                    iconPath: Icons.bolt
                    title: qsTranslate("SettingsPage", "Frame rate")
                    Segmented {
                        maxWidth: pcScreenFpsRow.width
                        options: [
                            { value: "0", label: qsTranslate("SettingsPage", "Follow phone") },
                            { value: "15", label: "15" },
                            { value: "30", label: "30" },
                            { value: "60", label: "60" },
                            { value: "90", label: "90" }
                        ]
                        value: String(Preferences.pcScreenFps)
                        onPicked: (value) => Preferences.pcScreenFps = Number(value)
                    }
                }
            }
        }
    }
}
